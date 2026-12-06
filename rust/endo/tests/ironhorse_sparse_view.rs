//! Short views over a large published buffer, including private replay.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_snapshot::store_sections::{split_small_state, SmallSection};
use ironhorse_store_sqlite::{trial_map::TrialReadAccess, SqliteHeapStore};
use ironhorse_vm::CHUNK_EXTENT_BYTES;
use std::ops::Range;

const FUEL: u64 = 1_000_000;
const EXPECTED: &[u8] = &[17, 18, 0x10, 0x20, 0x30, 0x40, 23, 24];

fn program(length: usize) -> Program {
    let seed = format!(
        "globalThis.key = {{}}; globalThis.m = new Map([[key, 17]]);
         globalThis.buffer = new ArrayBuffer({length});
         globalThis.first = new Uint8Array(buffer, 0, 1);
         globalThis.target = new Uint8Array(buffer, {length} - 8, 8);
         globalThis.alias = new Uint8Array(buffer, {length} - 8, 8);
         globalThis.dv = new DataView(buffer, {length} - 8, 8);
         globalThis.middle = new Uint8Array(buffer, {length} / 2, 3);
         middle[0] = 165; middle[1] = 237; middle[2] = 66;
         first[0] = 91; alias[1] = 18; alias[6] = 23; alias[7] = 24;"
    );
    Program::compile_reference(
        &[
            ("modify", "harden(target); alias[0] = m.get(key); dv.setUint32(2, 0x10203040, false); emit(target);"),
            ("read", "if (first[0] === 91 && dv.getUint32(2, true) === 0x40302010) emit(alias);"),
            ("refuse", "6 * 7;"),
            ("audit", "emit(middle);"),
        ],
        7,
        &seed,
    )
    .unwrap()
}

fn unselected_extents(store: &impl HeapStore, length: usize) -> Range<u32> {
    // Read the committed BLOC offset out of the selected fixture's fixed
    // buffer row. This independent observation precedes the measured attachment.
    let framed = store.read_small_state().unwrap();
    let section = split_small_state(&framed).unwrap()[SmallSection::Buffers.id() as usize];
    let (count, rows) = section.split_at(4);
    let count = u32::from_be_bytes(count.try_into().unwrap()) as usize;
    assert_eq!(rows.len(), 13 * count);
    let mut offsets = rows.chunks_exact(13).filter_map(|row| {
        assert_eq!(row[12], 0);
        let len = u32::from_be_bytes(row[8..12].try_into().unwrap());
        (len as usize == length).then(|| u32::from_be_bytes(row[4..8].try_into().unwrap()))
    });
    let start = offsets.next().unwrap();
    assert!(offsets.next().is_none());
    let range = start / CHUNK_EXTENT_BYTES + 1..(start + length as u32 - 8) / CHUNK_EXTENT_BYTES;
    assert!(!range.is_empty());
    range
}

fn published<S: HeapStore>(writer: &DeliveryMachine<S>, frontier: u64, expected: &[u8]) {
    let state = writer.committed().unwrap();
    assert_eq!(state.frontier, frontier);
    let effects = &state.pending.last().unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].tag, 7);
    assert_eq!(effects[0].bytes, expected);
}

fn run<S: HeapStore + 'static>(
    store: S,
    length: usize,
    open: impl Fn(S) -> S,
    observe: impl Fn(&S, &Range<u32>, &str),
) -> (u64, u64) {
    let seed = DeliveryMachine::create_indexed(store, program(length), Limits::default(), b"seed")
        .unwrap()
        .into_store();
    let protected = unselected_extents(&seed, length);
    let resume = |store| {
        DeliveryMachine::resume_indexed(open(store), program(length), Limits::default()).unwrap()
    };

    let mut writer = resume(seed);
    let before = writer.committed_metadata().unwrap();
    let funded = writer.deliver(1, "modify", FUEL).unwrap();
    writer.abort().unwrap();
    assert_eq!(writer.committed_metadata().unwrap(), before);
    let store = writer.into_store();
    observe(&store, &protected, "funded then aborted");

    let mut writer = resume(store);
    let exact = writer.deliver(1, "modify", funded.whole).unwrap();
    assert_eq!(exact.raw, funded.raw);
    assert_eq!(exact.remaining, 0);
    assert!(matches!(
        writer.deliver(2, "refuse", 0),
        Err(Error::Fuel { .. })
    ));
    assert_eq!(writer.usage().replay_executions, 1);
    assert_eq!(writer.usage().replay_raw, u128::from(exact.raw));
    assert_eq!(writer.committed_metadata().unwrap(), before);
    writer.publish([1; 16], b"modified").unwrap();
    published(&writer, 1, EXPECTED);
    let store = writer.into_store();
    observe(&store, &protected, "private replay and publication");

    let mut writer = resume(store);
    let read = writer.deliver(2, "read", FUEL).unwrap();
    writer.publish([2; 16], b"read").unwrap();
    published(&writer, 2, EXPECTED);
    let store = writer.into_store();
    observe(&store, &protected, "reopened alias read");

    // This distinct delivery intentionally reads an interior extent after
    // the small-work measurement. Nonuniform data catches lost cold rows.
    let mut writer = resume(store);
    writer.deliver(3, "audit", FUEL).unwrap();
    writer.publish([3; 16], b"checked interior").unwrap();
    published(&writer, 3, &[165, 237, 66]);
    (funded.raw, read.raw)
}

#[test]
#[ignore = "explicit native SQLite fixture with 100 MiB of retained guest bytes"]
fn sparse_short_views_replay_and_reopen() {
    let mut receipts = None;
    for mib in [1, 100] {
        let length = mib * 1024 * 1024;
        let memory = run(
            MemoryStore::new_reference_publication(),
            length,
            |s| s,
            |_, _, _| {},
        );
        if let Some(previous) = receipts {
            assert_eq!(memory, previous);
        }
        receipts = Some(memory);
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("reference.sqlite");
        let profile = program(length).profile();
        let sqlite = run(
            SqliteHeapStore::create_reference_publication(&db, profile).unwrap(),
            length,
            |store| {
                store.close().unwrap();
                let next = SqliteHeapStore::open_reference_publication(&db, profile).unwrap();
                next.start_trial_read_trace();
                next
            },
            |store, protected, phase| {
                let reads: Vec<_> = store
                    .take_trial_read_trace()
                    .into_iter()
                    .filter_map(|entry| match entry {
                        TrialReadAccess::ChunkExtent { extent, .. } => Some(extent),
                        _ => None,
                    })
                    .collect();
                assert!(!reads.is_empty(), "missing trace for {phase}");
                let unrelated = reads
                    .iter()
                    .filter(|extent| protected.contains(extent))
                    .count();
                println!(
                    "sparse-view {mib} MiB {phase}: {} chunk reads, {unrelated} interior",
                    reads.len()
                );
                assert_eq!(unrelated, 0, "{phase} loaded unrelated buffer rows");
            },
        );
        assert_eq!(sqlite, memory);
        println!(
            "sparse-view {mib} MiB: modify={} read={}",
            memory.0, memory.1
        );
    }
}
