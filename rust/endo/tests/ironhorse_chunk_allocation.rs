//! Empty reusable-chunk summaries through indexed native publication.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreManifest};
use ironhorse_store_sqlite::{trial_map::TrialReadAccess, SqliteHeapStore};
use ironhorse_vm::DeliveryReceipt;
use rusqlite::{params, Connection};
use std::path::Path;

const FUEL: u64 = 1_000_000;
const SUMMARY_KEY: &str = "native-publication:empty-chunk-free-list:v1";

fn catalog(blocks: usize) -> Program {
    // Each string has a 65,532-byte payload and a four-byte header.
    // Keep these ordinary payloads live without adding buffer restore rows.
    let seed = format!(
        r#"
        globalThis.key = {{ id: 1 }};
        globalThis.m = new Map([[key, 7]]);
        globalThis.history = [];
        for (let i = 0; i < {blocks}; ++i) {{
            globalThis.history.push("\v".repeat(32766));
        }}
        globalThis.count = 0;
        "#
    );
    let scripts = [
        (
            "allocate",
            r#"
            const out = new Uint8Array(3);
            count += 1;
            out[0] = m.get(key);
            out[1] = history[0].charCodeAt(0);
            out[2] = count;
            emit(out);
            "#,
        ),
        ("trigger", "6 * 7;"),
        (
            "read",
            "const out = new Uint8Array(2); out[0] = count; out[1] = history[0].charCodeAt(0); emit(out);",
        ),
    ];
    Program::compile_reference(&scripts, 7, &seed).unwrap()
}

fn bootstrap<S: HeapStore + 'static>(store: S, blocks: usize) -> (S, StoreManifest) {
    let writer =
        DeliveryMachine::create_indexed(store, catalog(blocks), Limits::default(), b"seed")
            .unwrap();
    assert_eq!(writer.committed_metadata().unwrap().frontier, 0);
    let store = writer.into_store();
    let manifest = store.manifest().unwrap();
    assert!(manifest.chunk_len >= (blocks * 65536) as u64);
    assert!(store.has_no_reusable_chunks(&manifest).unwrap());
    (store, manifest)
}

fn effects<S: HeapStore>(writer: &DeliveryMachine<S>, frontier: u64, bytes: &[u8]) {
    let published = writer.committed().unwrap();
    assert_eq!(published.frontier, frontier);
    let output = &published.pending.last().unwrap().effects;
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].tag, 7);
    assert_eq!(&output[0].bytes, bytes);
}

fn exercise<S: HeapStore + 'static>(
    store: S,
    reopen: impl Fn(S) -> S,
    blocks: usize,
    seed_manifest: &StoreManifest,
    inspect_checkpoint: impl FnOnce(&S),
) -> (DeliveryReceipt, u128, u128) {
    let resume =
        |store| DeliveryMachine::resume_indexed(store, catalog(blocks), Limits::default()).unwrap();
    println!("phase cold-funded");
    let mut writer = resume(reopen(store));
    let seed = writer.committed_metadata().unwrap();
    let funded = writer.deliver(1, "allocate", FUEL).unwrap();
    assert_eq!(writer.committed_metadata().unwrap(), seed);

    println!("phase abort-and-cold-exact");
    writer.abort().unwrap();
    let store = writer.into_store();
    assert_eq!(&store.manifest().unwrap(), seed_manifest);
    assert!(store.has_no_reusable_chunks(seed_manifest).unwrap());
    let mut writer = resume(reopen(store));
    assert_eq!(writer.committed_metadata().unwrap(), seed);
    let exact = writer.deliver(1, "allocate", funded.whole).unwrap();
    assert_eq!(exact.raw, funded.raw);
    assert_eq!(exact.whole, funded.whole);
    assert_eq!(exact.remaining, 0);

    println!("phase private-prefix-replay");
    assert!(matches!(
        writer.deliver(2, "trigger", 0),
        Err(Error::Fuel { .. })
    ));
    let usage = writer.usage();
    assert_eq!(usage.replay_executions, 1);
    assert_eq!(usage.replay_raw, u128::from(exact.raw));
    assert_eq!(writer.committed_metadata().unwrap(), seed);

    println!("phase publish-and-reopen");
    writer.publish([1; 16], b"reconstructed").unwrap();
    effects(&writer, 1, &[7, 11, 1]);
    let store = writer.into_store();
    let committed_manifest = store.manifest().unwrap();
    assert_ne!(committed_manifest.token, seed_manifest.token);
    assert!(committed_manifest.chunk_len > seed_manifest.chunk_len);
    assert!(store.has_no_reusable_chunks(&committed_manifest).unwrap());
    assert!(!store.has_no_reusable_chunks(seed_manifest).unwrap());
    inspect_checkpoint(&store);

    let mut writer = resume(reopen(store));
    writer.deliver(2, "read", FUEL).unwrap();
    writer.publish([2; 16], b"read reopened").unwrap();
    effects(&writer, 2, &[1, 11]);
    println!(
        "result raw={} whole={} gross={} dispatches={} effects=070b01 reopened=010b",
        exact.raw, exact.whole, usage.replay_gross_raw, usage.replay_dispatches
    );
    (exact, usage.replay_gross_raw, usage.replay_dispatches)
}

#[test]
fn empty_chunk_summary_survives_reference_publication_replay() {
    for blocks in [1, 64] {
        println!("case store=memory blocks={blocks} summary=valid");
        let (memory, manifest) = bootstrap(MemoryStore::new_reference_publication(), blocks);
        let bootstrap_writes = memory.last_commit_stats().chunk_extents_written;
        let expected = exercise(
            memory,
            |store| store,
            blocks,
            &manifest,
            |store| {
                let incremental_writes = store.last_commit_stats().chunk_extents_written;
                assert!(bootstrap_writes >= blocks);
                assert!((1..=2).contains(&incremental_writes));
                println!("checkpoint bootstrap_chunk_rows={bootstrap_writes} incremental_chunk_rows={incremental_writes}");
            },
        );

        println!("case store=sqlite blocks={blocks} summary=valid");
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("reference.sqlite");
        let profile = catalog(blocks).profile();
        let store = SqliteHeapStore::create_reference_publication(&db, profile).unwrap();
        let (store, manifest) = bootstrap(store, blocks);
        let reopen = |store: SqliteHeapStore| {
            store.close().unwrap();
            SqliteHeapStore::open_reference_publication(&db, profile).unwrap()
        };
        assert_eq!(exercise(store, reopen, blocks, &manifest, |_| {}), expected);
    }
}

#[derive(Clone, Copy, Debug)]
enum Summary {
    Valid,
    Missing,
    Epoch,
    Token,
    Geometry,
}

fn replace_summary(path: &Path, manifest: &StoreManifest, change: Summary) {
    let conn = Connection::open(path).unwrap();
    let mut bytes: Vec<u8> = conn
        .query_row(
            "SELECT value FROM meta WHERE key=?1",
            [SUMMARY_KEY],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(bytes.len(), 32);
    assert_eq!(&bytes[..8], &manifest.epoch.to_be_bytes());
    assert_eq!(&bytes[8..24], &manifest.token.0);
    assert_eq!(&bytes[24..], &manifest.chunk_len.to_be_bytes());
    let index = match change {
        Summary::Valid => return,
        Summary::Missing => {
            assert_eq!(
                conn.execute("DELETE FROM meta WHERE key=?1", [SUMMARY_KEY])
                    .unwrap(),
                1
            );
            return;
        }
        Summary::Epoch => 7,
        Summary::Token => 23,
        Summary::Geometry => 31,
    };
    bytes[index] ^= 1;
    assert_eq!(
        conn.execute(
            "UPDATE meta SET value=?1 WHERE key=?2",
            params![bytes, SUMMARY_KEY]
        )
        .unwrap(),
        1
    );
}

#[test]
fn sqlite_chunk_summary_falls_back_when_missing_or_mismatched() {
    let blocks = 64;
    let mut expected = None;
    for change in [
        Summary::Valid,
        Summary::Missing,
        Summary::Epoch,
        Summary::Token,
        Summary::Geometry,
    ] {
        println!("case store=sqlite blocks={blocks} summary={change:?}");
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("reference.sqlite");
        let profile = catalog(blocks).profile();
        let store = SqliteHeapStore::create_reference_publication(&db, profile).unwrap();
        let (store, seed_manifest) = bootstrap(store, blocks);
        store.close().unwrap();
        replace_summary(&db, &seed_manifest, change);

        let open = || SqliteHeapStore::open_reference_publication(&db, profile).unwrap();
        let store = open();
        assert_eq!(store.manifest().unwrap(), seed_manifest);
        assert_eq!(
            store.has_no_reusable_chunks(&seed_manifest).unwrap(),
            matches!(change, Summary::Valid)
        );
        println!("phase cold-allocation");
        store.start_trial_read_trace();
        let mut writer =
            DeliveryMachine::resume_indexed(store, catalog(blocks), Limits::default()).unwrap();
        let receipt = writer.deliver(1, "allocate", FUEL).unwrap();
        let store = writer.into_store();
        let (accesses, transferred) = store
            .take_trial_read_trace()
            .into_iter()
            .filter_map(|access| match access {
                TrialReadAccess::ChunkExtent { bytes, .. } => Some(bytes),
                _ => None,
            })
            .fold((0, 0), |(rows, bytes), size| (rows + 1, bytes + size));
        assert_eq!(store.trial_read_counts().chunk_extents, accesses as u64);
        let (expected_receipt, summarized_accesses, summarized_bytes) =
            *expected.get_or_insert((receipt, accesses, transferred));
        assert_eq!(receipt, expected_receipt, "{change:?}");
        if !matches!(change, Summary::Valid) {
            assert!(accesses >= summarized_accesses + blocks / 2, "{change:?}");
            assert!(
                transferred >= summarized_bytes + blocks / 2 * 65536,
                "{change:?}"
            );
        }
        assert_eq!(store.manifest().unwrap(), seed_manifest);
        store.close().unwrap();

        println!("phase fallback-publish");
        let mut writer =
            DeliveryMachine::resume_indexed(open(), catalog(blocks), Limits::default()).unwrap();
        assert_eq!(writer.deliver(1, "allocate", FUEL).unwrap(), receipt);
        writer.publish([1; 16], b"published").unwrap();
        effects(&writer, 1, &[7, 11, 1]);
        writer.into_store().close().unwrap();

        println!("phase fallback-reopen");
        let store = open();
        let manifest = store.manifest().unwrap();
        assert!(
            store.has_no_reusable_chunks(&manifest).unwrap(),
            "{change:?}"
        );
        let writer =
            DeliveryMachine::resume_indexed(store, catalog(blocks), Limits::default()).unwrap();
        effects(&writer, 1, &[7, 11, 1]);
        println!(
            "result raw={} whole={} effects=070b01 chunk_rows={accesses} chunk_bytes={transferred}",
            receipt.raw, receipt.whole,
        );
    }
}
