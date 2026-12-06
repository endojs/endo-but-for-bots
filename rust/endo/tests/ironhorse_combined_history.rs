#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::{
    PublicationHead, PublicationRequest, PublicationSnapshot, Reconciliation,
};
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_snapshot::SnapshotError;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{DeliveryCompletion, DeliveryReceipt, Payload};
use sha2::{Digest, Sha256};

const FUEL: u64 = 1_000_000;
const TAG: u32 = 7;
const SEED_SIZE: usize = 8;
const BEFORE: &[u8] = &[0, 41, 21, 0];
const A: &[u8] = &[1, 17, 24, 41];
const B: &[u8] = &[2, 64, 29, 41];
const AWAIT: &[u8] = &[3, 64, 36, 41];
const REACTION: &[u8] = &[4, 36];
const FINALIZER: &[u8] = &[5, 91];
const AFTER: &[u8] = &[6, 1, 41, 64, 36];
const FINALIZER_REACTION: &[u8] = &[7, 92];
// Captured at d319452f9, with identical results in all small-history arms.
const EXPECTED_RECEIPTS: &[(u64, u64)] = &[
    (6_311_889, 96),
    (8_704_721, 132),
    (18_067_746, 275),
    (214_695_936, 3_276),
    (7_540_865, 115),
    (8_085_408, 123),
    (0, 0),
    (1_721_737, 26),
    (7_540_865, 115),
    (378_136, 5),
];

// Absolute receipts frozen from qualified SQLite with one million live rows.
const LARGE_MILLION_RECEIPTS: &[(u64, u64)] = &[
    (6_311_889, 96),
    (8_704_721, 132),
    (18_067_746, 275),
    (327_892_402_176, 5_003_241),
    (7_540_865, 115),
    (8_544_168, 130),
    (0, 0),
];

const SCRIPTS: &[(&str, &str)] = &[
    ("retire", "m.clear(); m.set(selectedKey, selectedValue); 0;"),
    ("throw", "throw 95;"),
    (
        "point",
        r#"
        const value = m.get(selectedKey);
        if (value !== selectedValue || !value || m.size !== population) throw 90;
        emit(new Uint8Array([0, value.marker, readCell(), awaitingDone]));
    "#,
    ),
    (
        "A",
        r#"
        const value = m.get(selectedKey);
        if (value !== selectedValue || left.buffer !== right.buffer || awaitingDone) throw 91;
        harden(left);
        right[0] += 17;
        const cell = advance(3);
        emit(new Uint8Array([1, left[1], cell, value.marker]));
    "#,
    ),
    (
        "B",
        r#"
        const value = m.get(selectedKey);
        if (value !== selectedValue || left.buffer !== right.buffer || awaitingDone) throw 92;
        right[0] += 47;
        const cell = advance(5);
        resolveAwait(7);
        emit(new Uint8Array([2, left[1], cell, value.marker]));
    "#,
    ),
    (
        "after",
        r#"
        const value = m.get(selectedKey);
        if (value !== selectedValue || left.buffer !== right.buffer || !awaitingDone) throw 93;
        emit(new Uint8Array([6, weak.deref() === undefined, value.marker, left[1], readCell()]));
    "#,
    ),
];

fn program(size: usize) -> Program {
    collection_program(size, false)
}

fn large_program(size: usize) -> Program {
    collection_program(size, true)
}

fn collection_program(size: usize, large: bool) -> Program {
    let init = format!(
        r#"
        globalThis.population = {size};
        globalThis.m = new Map();
        for (let i = 0; i < population; i++) {{
            const key = {{ ordinal: i }};
            const value = {{ marker: i + 40 }};
            m.set(key, value);
            if (i === 1) {{
                globalThis.selectedKey = key;
                globalThis.selectedValue = value;
            }}
        }}
        const buffer = new ArrayBuffer(8);
        globalThis.left = new Uint8Array(buffer, 1, 4);
        globalThis.right = new Uint8Array(buffer, 2, 3);
        globalThis.awaitingDone = false;
        (() => {{
            let cell = 21;
            globalThis.readCell = () => cell;
            globalThis.advance = by => cell += by;
            const pending = new Promise(resolve => {{ globalThis.resolveAwait = resolve; }});
            const result = (async () => {{
                const available = await pending;
                cell += available;
                const value = m.get(selectedKey);
                if (value !== selectedValue || left.buffer !== right.buffer) throw 94;
                awaitingDone = true;
                emit(new Uint8Array([3, left[1], cell, value.marker]));
                return cell;
            }})();
            result.then(value => emit(new Uint8Array([4, value])));
        }})();
        globalThis.registry = new FinalizationRegistry(held => {{
            emit(new Uint8Array([5, held]));
            Promise.resolve().then(() => emit(new Uint8Array([7, held + 1])));
        }});
        (() => {{
            const target = {{ onlyWeak: true }};
            registry.register(target, 91);
            globalThis.weak = new WeakRef(target);
        }})();
        0;
    "#
    );
    if large {
        let init = init
            .replace(
                "emit(new Uint8Array([5, held]));",
                "if (held !== expectedHold) throw 96; emit(new Uint8Array([5, held.tag]));",
            )
            .replace("held + 1", "held.tag + 1")
            .replace(
                "registry.register(target, 91);",
                "globalThis.expectedHold = { tag: 91 }; registry.register(target, expectedHold);
\
                      registry.register(selectedValue, { tag: 151 });",
            );
        let mut scripts = SCRIPTS.to_vec();
        scripts.push(("grow", "m.set(-1, 255); 0;"));
        Program::compile_large_collection(&scripts, TAG, &init).unwrap()
    } else {
        Program::compile_collection(SCRIPTS, TAG, &init).unwrap()
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Observation {
    receipts: Vec<DeliveryReceipt>,
    b_short: String,
    collection_short: String,
    effects: Vec<Vec<u8>>,
}

fn turn<S: HeapStore + 'static>(
    machine: DeliveryMachine<S>,
    catalog: &impl Fn() -> Program,
    reopen: &impl Fn(S) -> S,
) -> DeliveryMachine<S> {
    let before = machine.committed().unwrap();
    let restored =
        DeliveryMachine::resume_indexed(reopen(machine.into_store()), catalog(), Limits::default())
            .expect("reopen committed state");
    assert_eq!(restored.committed().unwrap(), before);
    restored
}

fn effects<S: HeapStore>(machine: &DeliveryMachine<S>) -> Vec<Vec<u8>> {
    machine
        .committed()
        .unwrap()
        .pending
        .into_iter()
        .flat_map(|batch| batch.effects)
        .map(|effect| {
            assert_eq!(effect.tag, TAG);
            effect.bytes
        })
        .collect()
}

fn publish<S: HeapStore + 'static>(
    machine: &mut DeliveryMachine<S>,
    id: u8,
    frontier: u64,
    expected: &[&[u8]],
) {
    machine
        .publish([id; 16], &[id])
        .unwrap_or_else(|e| panic!("publish {id}, frontier {frontier}: {e:?}"));
    assert_eq!(machine.committed_metadata().unwrap().frontier, frontier);
    let output = effects(machine);
    assert_eq!(output, expected);
    println!("publish transaction={id} frontier={frontier} effects={output:?}");
}

fn calibrate() -> DeliveryReceipt {
    let mut machine = DeliveryMachine::create_indexed(
        MemoryStore::new_collection_publication(),
        program(SEED_SIZE),
        Limits::default(),
        b"calibration",
    )
    .expect("combined calibration seed");
    machine.deliver(1, "point", FUEL).unwrap();
    publish(&mut machine, 1, 1, &[BEFORE]);
    machine.deliver(2, "A", FUEL).expect("calibration A");
    let result = machine.deliver(3, "B", FUEL).expect("calibration B");
    publish(&mut machine, 2, 3, &[BEFORE, A, B, AWAIT, REACTION]);
    result
}

fn assert_ab_batch(snapshot: &PublicationSnapshot, predecessor: PublicationHead) {
    assert_eq!(snapshot.frontier, 3);
    assert_eq!(snapshot.pending.len(), 2);
    let first = &snapshot.pending[0];
    assert_eq!(first.effects.len(), 1);
    assert_eq!(first.effects[0].tag, TAG);
    assert_eq!(first.effects[0].bytes, BEFORE);

    let ab = &snapshot.pending[1];
    assert_eq!(ab.proof.id, [2; 16]);
    assert_eq!(ab.proof.expected, predecessor);
    assert_eq!(ab.proof.committed, snapshot.head);
    assert_eq!(snapshot.last_proof, Some(ab.proof));
    assert_eq!(snapshot.head.revision, predecessor.revision + 1);
    assert_ne!(snapshot.head.heap, predecessor.heap);
    assert!(ab.effects.iter().all(|effect| effect.tag == TAG));
    assert_eq!(
        ab.effects
            .iter()
            .map(|effect| effect.bytes.as_slice())
            .collect::<Vec<_>>(),
        [A, B, AWAIT, REACTION],
    );
}

fn normal_ab<S: HeapStore + 'static>(mut machine: DeliveryMachine<S>) -> DeliveryMachine<S> {
    let predecessor = machine.committed_metadata().unwrap().head;
    publish(&mut machine, 2, 3, &[BEFORE, A, B, AWAIT, REACTION]);
    assert_ab_batch(&machine.committed().unwrap(), predecessor);
    machine
}

fn history_until_notification<S: HeapStore + 'static>(
    store: S,
    reopen: &impl Fn(S) -> S,
    cold: bool,
    label: &str,
    size: usize,
    catalog: impl Fn() -> Program,
    collect_fuel: u64,
    b: DeliveryReceipt,
    publish_ab: impl FnOnce(DeliveryMachine<S>) -> DeliveryMachine<S>,
) -> (DeliveryMachine<S>, Vec<DeliveryReceipt>, Error, Error) {
    println!(
        "history backend={label} reopen={cold} profile={:?} limits={:?} size={size}",
        catalog().profile(),
        Limits::default()
    );
    let mut machine =
        DeliveryMachine::create_indexed(store, catalog(), Limits::default(), b"combined seed")
            .unwrap_or_else(|e| panic!("create {label}: {e:?}"));
    assert_eq!(effects(&machine), Vec::<Vec<u8>>::new());
    if cold {
        machine = turn(machine, &catalog, reopen);
    }
    println!("stage backend={label} point");
    let point = machine
        .deliver(1, "point", 10_000)
        .expect("point while await pending");
    publish(&mut machine, 1, 1, &[BEFORE]);
    if cold {
        machine = turn(machine, &catalog, reopen);
    }
    let predecessor = machine.committed().unwrap();
    println!("stage backend={label} A");
    let a = machine.deliver(2, "A", 12_000).expect("A");
    assert_eq!(machine.usage().output_records, 1);
    assert_eq!(machine.committed().unwrap(), predecessor);
    println!(
        "stage backend={label} B low exact-minus-one={}",
        b.whole - 1
    );
    let b_short = machine.deliver(3, "B", b.whole - 1).unwrap_err();
    assert!(matches!(b_short,
        Error::Fuel { attempted_whole: Some(whole), remaining: 0, .. } if whole == b.whole));
    let replay = machine.usage();
    assert_eq!(replay.inputs, 1);
    assert_eq!(replay.output_records, 1);
    assert_eq!(replay.replay_executions, 1);
    assert_eq!(replay.replay_raw, u128::from(a.raw));
    assert_eq!(machine.committed().unwrap(), predecessor);
    println!("refusal backend={label} exact={b:?} error={b_short:?} replay={replay:?}");
    let b_exact = machine
        .deliver(3, "B", b.whole)
        .expect("retry B at exact fuel");
    assert_eq!(
        (b_exact.raw, b_exact.whole, b_exact.remaining),
        (b.raw, b.whole, 0)
    );
    machine = publish_ab(machine);
    if cold {
        machine = turn(machine, &catalog, reopen);
    }

    let predecessor = machine.committed().unwrap();
    println!("stage backend={label} collect");
    let collect = machine.collect(4, collect_fuel).expect("collect");
    assert_eq!(machine.usage().output_records, 0);
    machine.abort().expect("abort calibrated collection");
    let collection_short = machine.collect(4, collect.whole - 1).unwrap_err();
    assert!(matches!(collection_short,
        Error::Fuel { attempted_whole: Some(whole), remaining: 0, .. } if whole == collect.whole));
    assert_eq!(machine.committed().unwrap(), predecessor);
    let exact_collect = machine.collect(4, collect.whole).expect("collect exact");
    assert_eq!(
        (exact_collect.raw, exact_collect.remaining),
        (collect.raw, 0)
    );
    assert_eq!(machine.usage().output_records, 0);
    if size >= 4_097 {
        assert!(matches!(
            machine.deliver(5, "after", 0),
            Err(Error::Fuel { .. })
        ));
        let replay = machine.usage();
        assert_eq!(replay.inputs, 1);
        assert_eq!(replay.replay_executions, 1);
        assert_eq!(replay.replay_raw, u128::from(exact_collect.raw));
        assert_eq!(replay.output_records, 0);
        assert_eq!(machine.committed().unwrap(), predecessor);
    }
    publish(&mut machine, 3, 4, &[BEFORE, A, B, AWAIT, REACTION]);
    if cold {
        machine = turn(machine, &catalog, reopen);
    }
    println!("stage backend={label} after and notify");
    let after = machine
        .deliver(5, "after", 50_000)
        .expect("observe weak and strong roots");
    publish(&mut machine, 4, 5, &[BEFORE, A, B, AWAIT, REACTION, AFTER]);
    let notify = machine.notify_finalizations(6, 100_000).expect("notify");
    let final_effects = [
        BEFORE,
        A,
        B,
        AWAIT,
        REACTION,
        AFTER,
        FINALIZER,
        FINALIZER_REACTION,
    ];
    publish(&mut machine, 5, 6, &final_effects);
    if cold {
        machine = turn(machine, &catalog, reopen);
    }
    let duplicate = machine
        .notify_finalizations(7, 100_001)
        .expect("second notify");
    assert_eq!(machine.usage().output_records, 0);
    publish(&mut machine, 6, 7, &final_effects);
    (
        machine,
        vec![point, a, b_exact, exact_collect, after, notify, duplicate],
        b_short,
        collection_short,
    )
}

fn history<S: HeapStore + 'static>(
    store: S,
    reopen: impl Fn(S) -> S,
    cold: bool,
    label: &str,
    b: DeliveryReceipt,
    publish_ab: impl FnOnce(DeliveryMachine<S>) -> DeliveryMachine<S>,
    maintain: impl FnOnce(S, PublicationHead) -> S,
) -> Observation {
    let (mut machine, mut receipts, b_short, collection_short) = history_until_notification(
        store,
        &reopen,
        cold,
        label,
        SEED_SIZE,
        || program(SEED_SIZE),
        FUEL,
        b,
        publish_ab,
    );
    let size = SEED_SIZE;
    let final_effects = [
        BEFORE,
        A,
        B,
        AWAIT,
        REACTION,
        AFTER,
        FINALIZER,
        FINALIZER_REACTION,
    ];
    let retire = machine
        .deliver(8, "retire", 100_003)
        .expect("retire Map generation");
    publish(&mut machine, 7, 8, &final_effects);
    let checkpoint = machine.committed().unwrap();
    let store = maintain(reopen(machine.into_store()), checkpoint.head);
    let mut machine =
        DeliveryMachine::resume_indexed(store, program(size), Limits::default()).unwrap();
    assert_eq!(machine.committed().unwrap(), checkpoint);
    let post_maintenance = machine
        .deliver(9, "after", 100_002)
        .expect("post-maintenance point");
    let expected = [final_effects.as_slice(), &[AFTER]].concat();
    publish(&mut machine, 8, 9, &expected);
    let before_throw = machine.committed_metadata().unwrap();
    let thrown = machine
        .deliver(10, "throw", 313)
        .expect("stage guest throw");
    assert_eq!(machine.usage().output_records, 0);
    publish(&mut machine, 9, 10, &expected);
    let snapshot = machine.committed().unwrap();
    for (completion, expected) in [
        (DeliveryCompletion::Throw, Reconciliation::Committed),
        (DeliveryCompletion::Return, Reconciliation::Unresolved),
    ] {
        let mut input = Sha256::new();
        input.update(before_throw.profile);
        input.update(before_throw.frontier.to_be_bytes());
        input.update([0]); // Script journal entry
        input.update(5_u64.to_be_bytes());
        input.update(b"throw");
        input.update(313_u64.to_be_bytes());
        input.update(thrown.raw.to_be_bytes());
        input.update([completion as u8]);
        input.update(0_u64.to_be_bytes()); // No output records
        let request = PublicationRequest {
            expected: before_throw.head,
            profile: before_throw.profile,
            id: [9; 16],
            input_count: 1,
            input_digest: input.finalize().into(),
            effects: Vec::new(),
            transaction: vec![9],
        };
        assert_eq!(snapshot.reconcile(&request, true), expected);
    }
    receipts.extend([retire, post_maintenance, thrown]);
    assert_eq!(
        receipts
            .iter()
            .map(|receipt| (receipt.raw, receipt.whole))
            .collect::<Vec<_>>(),
        EXPECTED_RECEIPTS,
    );
    assert!(matches!(
        b_short,
        Error::Fuel {
            attempted_raw: Some(18_067_746),
            last_settled_raw: 17_904_186,
            ..
        }
    ));
    assert!(matches!(
        collection_short,
        Error::Fuel {
            attempted_raw: Some(214_695_936),
            last_settled_raw: 214_630_400,
            ..
        }
    ));
    Observation {
        receipts,
        b_short: format!("{b_short:?}"),
        collection_short: format!("{collection_short:?}"),
        effects: effects(&machine),
    }
}

#[test]
fn combined_histories_memory_and_sqlite() {
    let b = calibrate();
    let memory = history(
        MemoryStore::new_collection_publication(),
        |s| s,
        false,
        "memory",
        b,
        normal_ab,
        |store, _| store,
    );
    let cold_memory = history(
        MemoryStore::new_collection_publication(),
        |s| s,
        true,
        "memory",
        b,
        normal_ab,
        |store, _| store,
    );
    assert_eq!(memory, cold_memory);
    let dir = tempfile::tempdir().unwrap();
    let profile = program(SEED_SIZE).profile();
    for cold in [false, true] {
        let path = dir.path().join(if cold { "cold.db" } else { "warm.db" });
        let sqlite = history(
            SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
            |store| {
                store.close().unwrap();
                SqliteHeapStore::open_collection_publication(&path, profile).unwrap()
            },
            cold,
            "sqlite",
            b,
            normal_ab,
            |store, _| store,
        );
        assert_eq!(memory, sqlite);
    }
    for maintenance in [false, true] {
        let path = dir
            .path()
            .join(if maintenance { "prune.db" } else { "keep.db" });
        let control = history(
            SqliteHeapStore::create_reclaiming_collection_publication(&path, profile).unwrap(),
            |store| {
                store.close().unwrap();
                SqliteHeapStore::open_reclaiming_collection_publication(&path, profile).unwrap()
            },
            true,
            "sqlite reclamation format",
            b,
            normal_ab,
            |mut store, head| {
                if maintenance {
                    let before = store.read_publication(profile).unwrap();
                    let manifest = store.manifest().unwrap();
                    let directory = store.mutable_map_directory().unwrap();
                    let removed = store
                        .prune_retired_map_rows(profile, head, SEED_SIZE as u32)
                        .unwrap();
                    assert_eq!(removed, SEED_SIZE as u32);
                    assert_eq!(store.read_publication(profile).unwrap(), before);
                    assert_eq!(store.manifest().unwrap(), manifest);
                    assert_eq!(store.mutable_map_directory().unwrap(), directory);
                    println!("maintenance physically removed rows={removed}");
                }
                store
            },
        );
        assert_eq!(memory, control);
    }
    println!("combined observation {memory:?}");
}

#[cfg(feature = "publication-test-hooks")]
fn lost_ab_reply(
    mut machine: DeliveryMachine<SqliteHeapStore>,
    reopen: &impl Fn(SqliteHeapStore) -> SqliteHeapStore,
    catalog: impl Fn() -> Program,
) -> DeliveryMachine<SqliteHeapStore> {
    use ironhorse_store_sqlite::set_publication_test_hook;
    thread_local! {
        static INJECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    fn discover_after_commit(committed: bool) -> Result<(), StoreError> {
        if committed && INJECT.replace(false) {
            return Err(StoreError::PublicationUncertain(
                "combined lost reply".into(),
            ));
        }
        Ok(())
    }
    let predecessor = machine.committed_metadata().unwrap().head;
    set_publication_test_hook(discover_after_commit);
    INJECT.set(true);
    assert!(matches!(
        machine.publish([2; 16], &[2]),
        Err(Error::Unresolved)
    ));
    assert!(!INJECT.get());
    assert!(matches!(machine.committed(), Err(Error::Unresolved)));
    let machine =
        DeliveryMachine::resume_indexed(reopen(machine.into_store()), catalog(), Limits::default())
            .unwrap();
    let committed = machine.committed().unwrap();
    assert_ab_batch(&committed, predecessor);
    assert_eq!(effects(&machine), &[BEFORE, A, B, AWAIT, REACTION]);
    println!(
        "lost committed SQLite publish reply; authoritative reopened frontier={}",
        committed.frontier
    );
    machine
}

#[cfg(feature = "publication-test-hooks")]
#[test]
fn combined_reopens_after_lost_sqlite_publish_reply() {
    let b = calibrate();
    let control = history(
        MemoryStore::new_collection_publication(),
        |s| s,
        true,
        "memory",
        b,
        normal_ab,
        |store, _| store,
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lost-reply.db");
    let profile = program(SEED_SIZE).profile();
    let reopen = |store: SqliteHeapStore| {
        store.close().unwrap();
        SqliteHeapStore::open_collection_publication(&path, profile).unwrap()
    };
    let recovered = history(
        SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
        reopen,
        true,
        "sqlite lost reply",
        b,
        |machine| lost_ab_reply(machine, &reopen, || program(SEED_SIZE)),
        |store, _| store,
    );
    assert_eq!(recovered, control);
}

fn assert_geometry_refusal<S: HeapStore + 'static>(machine: &mut DeliveryMachine<S>, ordinal: u64) {
    let predecessor = machine.committed().unwrap();
    let refused = machine.collect(ordinal, FUEL).unwrap_err();
    assert!(
        matches!(
            refused,
            Error::Store(StoreError::Unsupported("collection geometry limit"))
        ),
        "{refused:?}"
    );
    assert_eq!(machine.committed().unwrap(), predecessor);
    assert_eq!(machine.usage().inputs, 0);
    println!(
        "geometry refusal ordinal={ordinal} predecessor frontier={} error={refused:?}",
        predecessor.frontier
    );
}

// Independent post-close oracle. This offline scan is outside the measured point
// and does not warm any object record before that point. Measure root instance
// records separately from Map bodies, and from each object's subsidiary records.
fn map_root_reads(
    path: &std::path::Path,
    touched: &std::collections::BTreeSet<u32>,
    pages: &std::collections::BTreeSet<u32>,
) -> ([usize; 2], [usize; 2]) {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let mut query = db
        .prepare("SELECT ordinal, key_slot, value_slot FROM mutable_map_row")
        .unwrap();
    let mut rows = query.query([]).unwrap();
    let mut records = [0, 0];
    let mut transferred_pages = [0, 0];
    while let Some(row) = rows.next().unwrap() {
        let ordinal = row.get::<_, u64>(0).unwrap();
        for column in [1, 2] {
            let bytes = row.get_ref(column).unwrap().as_blob().unwrap();
            let slot = ironhorse_snapshot::decode_slot(bytes).unwrap();
            let Payload::Reference(root) = slot.value else {
                panic!("geometry fixture uses object keys and values");
            };
            let position = usize::from(ordinal != 1);
            if touched.contains(&root.0) {
                records[position] += 1;
            }
            if pages.contains(&(root.0 / ironhorse_snapshot::SLOTS_PER_PAGE)) {
                transferred_pages[position] += 1;
            }
        }
    }
    (records, transferred_pages)
}

fn sqlite_geometry(size: usize) {
    use ironhorse_store_sqlite::trial_map::TrialReadAccess;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("geometry.db");
    let profile = program(size).profile();
    let seed = DeliveryMachine::create_indexed(
        SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
        program(size),
        Limits::default(),
        b"geometry seed",
    )
    .unwrap_or_else(|error| panic!("geometry seed n={size}, profile={profile:?}: {error:?}"));
    let store = seed.into_store();
    let manifest = store.manifest().unwrap();
    let directory = store.mutable_map_directory().unwrap();
    assert_eq!(directory.0.len(), 1);
    assert_eq!(directory.0[0].count as usize, size);
    println!(
        "geometry seed n={size} profile={profile:?} slots={} chunks={} epoch={} file={}",
        manifest.slot_count,
        manifest.chunk_len,
        manifest.epoch,
        std::fs::metadata(&path).unwrap().len()
    );
    if size == 4_097 {
        assert!(manifest.slot_count < ironhorse_vm::NATIVE_COLLECTION_MAX_SLOTS);
        assert!(manifest.chunk_len < ironhorse_vm::NATIVE_COLLECTION_MAX_CHUNK_BYTES as u64);
    }
    store.close().unwrap();
    let open = || SqliteHeapStore::open_collection_publication(&path, profile).unwrap();
    let store = open();
    store.start_trial_read_trace();
    let mut machine =
        DeliveryMachine::resume_indexed(store, program(size), Limits::default()).unwrap();
    let clean = machine.deliver(1, "point", 30_000).unwrap();
    publish(&mut machine, 1, 1, &[BEFORE]);
    let store = machine.into_store();
    let trace = store.take_trial_read_trace();
    let selected_and_unrelated: Vec<_> = trace
        .iter()
        .copied()
        .filter_map(|read| match read {
            TrialReadAccess::MutableRow {
                owner,
                ordinal,
                bytes,
            } => Some((owner, ordinal, bytes)),
            _ => None,
        })
        .collect();
    println!(
        "cold point through detach n={size} heads={selected_and_unrelated:?} counters={:?}",
        store.trial_read_counts()
    );
    assert_eq!(
        selected_and_unrelated.len(),
        1,
        "expected only the selected Map body"
    );
    assert_eq!(
        selected_and_unrelated[0].1, 1,
        "selected guest object key ordinal"
    );
    store.close().unwrap();

    let touched = trace
        .iter()
        .filter_map(|read| match read {
            TrialReadAccess::SlotRecord { index, .. } => Some(*index),
            _ => None,
        })
        .collect();
    let pages = trace
        .iter()
        .filter_map(|read| match read {
            TrialReadAccess::SlotPage { page, .. } => Some(*page),
            _ => None,
        })
        .collect();
    let ([selected_roots, unrelated_roots], [page_selected, page_unrelated]) =
        map_root_reads(&path, &touched, &pages);
    assert_eq!(
        unrelated_roots, 0,
        "point fetched an individual unrelated instance record"
    );
    println!("cold point object roots n={size} records_selected={selected_roots} records_unrelated={unrelated_roots} page_selected={page_selected} page_unrelated={page_unrelated}");

    let store = open();
    store.start_trial_read_trace();
    let mut machine =
        DeliveryMachine::resume_indexed(store, program(size), Limits::default()).unwrap();
    assert_geometry_refusal(&mut machine, 2);
    let store = machine.into_store();
    let body_reads = store
        .take_trial_read_trace()
        .into_iter()
        .filter(|read| matches!(read, TrialReadAccess::MutableRow { .. }))
        .count();
    assert_eq!(body_reads, 0);
    println!("geometry refusal n={size} body_reads={body_reads}");
    store.close().unwrap();

    let mut machine =
        DeliveryMachine::resume_indexed(open(), program(size), Limits::default()).unwrap();
    assert_eq!(machine.deliver(2, "point", 30_000).unwrap(), clean);
    publish(&mut machine, 2, 2, &[BEFORE, BEFORE]);
}

#[test]
fn combined_geometry_refuses_row_4097_and_keeps_predecessor() {
    sqlite_geometry(4_097);
}

#[test]
#[ignore = "explicit million-entry SQLite diagnostic, use a release build"]
fn combined_million_entry_point_then_geometry_refusal() {
    sqlite_geometry(1_000_000);
}

fn receipt_prices(receipts: &[DeliveryReceipt]) -> Vec<(u64, u64)> {
    receipts
        .iter()
        .map(|receipt| (receipt.raw, receipt.whole))
        .collect()
}

fn assert_large_combined_receipts(receipts: &[DeliveryReceipt]) {
    assert_eq!(receipts.len(), 7);
    for index in [0, 1, 2, 4, 6] {
        assert_eq!(
            (receipts[index].raw, receipts[index].whole),
            EXPECTED_RECEIPTS[index]
        );
    }
    assert!(
        receipts[5].whole > 0,
        "qualified callback and continuation run"
    );
    let collection = &receipts[3];
    assert_eq!(collection.raw, collection.whole << 16);
    assert_eq!(collection.remaining, 0);
}

#[test]
fn large_collection_4097_profiles_replay_and_separate_notification() {
    let size = 4_097;
    let old = program(size).profile();
    let new = large_program(size).profile();
    assert_ne!(old, new);

    let b = calibrate();
    let (machine, memory, _, _) = history_until_notification(
        MemoryStore::new_collection_publication(),
        &|store| store,
        true,
        "large collection memory",
        size,
        || large_program(size),
        FUEL,
        b,
        normal_ab,
    );
    assert_large_combined_receipts(&memory);
    assert_eq!(machine.committed().unwrap().frontier, 7);

    let dir = tempfile::tempdir().unwrap();
    let old_path = dir.path().join("small.db");
    let new_path = dir.path().join("large.db");
    let old_machine = DeliveryMachine::create_indexed(
        SqliteHeapStore::create_collection_publication(&old_path, old).unwrap(),
        program(size),
        Limits::default(),
        b"old profile",
    )
    .unwrap();
    old_machine.into_store().close().unwrap();
    assert!(matches!(
        SqliteHeapStore::open_collection_publication(&old_path, new),
        Err(StoreError::Snapshot(
            SnapshotError::SignatureMismatch { .. }
        ))
    ));
    let mut old_machine = DeliveryMachine::resume_indexed(
        SqliteHeapStore::open_collection_publication(&old_path, old).unwrap(),
        program(size),
        Limits::default(),
    )
    .unwrap();
    assert_geometry_refusal(&mut old_machine, 1);
    old_machine.deliver(1, "point", FUEL).unwrap();
    publish(&mut old_machine, 1, 1, &[BEFORE]);

    let (sqlite_machine, sqlite, _, _) = history_until_notification(
        SqliteHeapStore::create_collection_publication(&new_path, new).unwrap(),
        &|store| {
            store.close().unwrap();
            SqliteHeapStore::open_collection_publication(&new_path, new).unwrap()
        },
        true,
        "large collection SQLite",
        size,
        || large_program(size),
        FUEL,
        b,
        normal_ab,
    );
    assert_eq!(memory, sqlite);
    let before = sqlite_machine.committed().unwrap();
    sqlite_machine.into_store().close().unwrap();
    assert!(matches!(
        SqliteHeapStore::open_collection_publication(&new_path, old),
        Err(StoreError::Snapshot(
            SnapshotError::SignatureMismatch { .. }
        ))
    ));
    let reopened = DeliveryMachine::resume_indexed(
        SqliteHeapStore::open_collection_publication(&new_path, new).unwrap(),
        large_program(size),
        Limits::default(),
    )
    .unwrap();
    assert_eq!(reopened.committed().unwrap(), before);
}

#[test]
fn large_collection_wide_death_refuses_publication_atomically() {
    let size = 4_097;
    let profile = large_program(size).profile();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide-death.db");
    let mut machine = DeliveryMachine::create_indexed(
        SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
        large_program(size),
        Limits::default(),
        b"wide death",
    )
    .unwrap();
    machine.deliver(1, "retire", FUEL).unwrap();
    publish(&mut machine, 1, 1, &[]);
    let predecessor = machine.committed().unwrap();

    machine.collect(2, FUEL).expect("stage wide death");
    assert_eq!(machine.usage().output_records, 0);
    assert!(matches!(
        machine.publish([2; 16], &[2]),
        Err(Error::Store(StoreError::Unsupported(
            "mutable publication control or geometry limit"
        )))
    ));
    assert_eq!(machine.committed().unwrap(), predecessor);
    machine.into_store().close().unwrap();
    let mut machine = DeliveryMachine::resume_indexed(
        SqliteHeapStore::open_collection_publication(&path, profile).unwrap(),
        large_program(size),
        Limits::default(),
    )
    .unwrap();
    assert_eq!(machine.committed().unwrap(), predecessor);
    machine.deliver(2, "retire", FUEL).unwrap();
    publish(&mut machine, 2, 2, &[]);
}

fn copy_closed_sqlite(source: &std::path::Path, target: &std::path::Path) {
    let mut wal = source.as_os_str().to_os_string();
    wal.push("-wal");
    let wal = std::path::PathBuf::from(wal);
    assert!(!wal.exists() || std::fs::metadata(&wal).unwrap().len() == 0);
    std::fs::copy(source, target).unwrap();
}

#[test]
#[ignore = "explicit million-entry SQLite collection diagnostic, use a release build"]
fn large_collection_million_replays_publishes_and_notifies() {
    let size = 1_000_000;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.db");
    let profile = large_program(size).profile();
    let open = || SqliteHeapStore::open_reclaiming_collection_publication(&path, profile).unwrap();
    let closes = std::cell::Cell::new(0);
    let reopen = |store: SqliteHeapStore| {
        let close = closes.get();
        closes.set(close + 1);
        let counts = store.trial_read_counts();
        if close == 1 {
            assert_eq!(counts.rows, 1, "cold point selected one Map body");
        }
        println!("million SQLite before close {close}: {counts:?}");
        store.close().unwrap();
        open()
    };
    let (machine, receipts, _, _) = history_until_notification(
        SqliteHeapStore::create_reclaiming_collection_publication(&path, profile).unwrap(),
        &reopen,
        true,
        "million live rows",
        size,
        || large_program(size),
        6_000_000,
        calibrate(),
        |machine| {
            #[cfg(feature = "publication-test-hooks")]
            return lost_ab_reply(machine, &reopen, || large_program(size));
            #[cfg(not(feature = "publication-test-hooks"))]
            normal_ab(machine)
        },
    );
    assert_eq!(receipt_prices(&receipts), LARGE_MILLION_RECEIPTS);
    assert!(
        receipts[3].whole > size as u64,
        "admission, one per indexed row, and marked slots"
    );
    println!("million collection receipts {receipts:?}");
    let final_effects = [
        BEFORE,
        A,
        B,
        AWAIT,
        REACTION,
        AFTER,
        FINALIZER,
        FINALIZER_REACTION,
    ];
    let predecessor = machine.committed().unwrap();
    assert_eq!(predecessor.frontier, 7);
    machine.into_store().close().unwrap();

    // This fork adds exactly one row without repeating the large initializer.
    {
        let fork = tempfile::tempdir_in(dir.path()).unwrap();
        let over_path = fork.path().join("over-limit.db");
        copy_closed_sqlite(&path, &over_path);
        let open_over = || {
            SqliteHeapStore::open_reclaiming_collection_publication(&over_path, profile).unwrap()
        };
        let mut over =
            DeliveryMachine::resume_indexed(open_over(), large_program(size), Limits::default())
                .unwrap();
        assert_eq!(over.committed().unwrap(), predecessor);
        over.deliver(8, "grow", FUEL).unwrap();
        publish(&mut over, 7, 8, &final_effects);
        let store = over.into_store();
        assert_eq!(store.mutable_map_directory().unwrap().0[0].count, 1_000_001);
        let manifest = store.manifest().unwrap();
        assert!(manifest.slot_count < 4_194_304);
        assert!(manifest.chunk_len <= 4 * 1024 * 1024);
        store.close().unwrap();
        let mut over =
            DeliveryMachine::resume_indexed(open_over(), large_program(size), Limits::default())
                .unwrap();
        assert_geometry_refusal(&mut over, 9);
        let store = over.into_store();
        assert_eq!(store.trial_read_counts().rows, 0);
        store.close().unwrap();
        let mut over =
            DeliveryMachine::resume_indexed(open_over(), large_program(size), Limits::default())
                .unwrap();
        assert_eq!(
            over.deliver(9, "after", 100_002).unwrap().raw,
            EXPECTED_RECEIPTS[8].0
        );
        let expected = [final_effects.as_slice(), &[AFTER]].concat();
        publish(&mut over, 8, 9, &expected);
    }
    let mut machine =
        DeliveryMachine::resume_indexed(open(), large_program(size), Limits::default()).unwrap();
    assert_eq!(machine.committed().unwrap(), predecessor);

    // Retire the million-row generation after qualifying its live collection.
    // Fork the same closed checkpoint, apply one bounded prune slice to one
    // copy, and prove that the ordinary consumer outcome is the same.
    machine.deliver(8, "retire", 100_003).unwrap();
    publish(&mut machine, 7, 8, &final_effects);
    let retired = machine.committed().unwrap();
    let directory_before = machine.into_store();
    assert_eq!(
        directory_before.mutable_map_directory().unwrap().0[0].count,
        1
    );
    directory_before.close().unwrap();
    let pruned_path = dir.path().join("pruned.db");
    copy_closed_sqlite(&path, &pruned_path);
    let mut ordinary = Vec::new();
    for (path, prune) in [(&path, false), (&pruned_path, true)] {
        let mut store =
            SqliteHeapStore::open_reclaiming_collection_publication(path, profile).unwrap();
        let manifest = store.manifest().unwrap();
        let directory = store.mutable_map_directory().unwrap();
        assert_eq!(store.read_publication(profile).unwrap(), retired);
        if prune {
            assert_eq!(
                store
                    .prune_retired_map_rows(profile, retired.head, 1_024)
                    .unwrap(),
                1_024
            );
        }
        assert_eq!(store.manifest().unwrap(), manifest);
        assert_eq!(store.mutable_map_directory().unwrap(), directory);
        let mut resumed =
            DeliveryMachine::resume_indexed(store, large_program(size), Limits::default()).unwrap();
        assert_eq!(resumed.committed().unwrap(), retired);
        ordinary.push(resumed.deliver(9, "after", 100_002).unwrap());
        let expected = [final_effects.as_slice(), &[AFTER]].concat();
        publish(&mut resumed, 8, 9, &expected);
    }
    assert_eq!(ordinary[0], ordinary[1]);
    assert_eq!((ordinary[0].raw, ordinary[0].whole), EXPECTED_RECEIPTS[8]);
}

#[test]
fn large_collection_chunk_geometry_refuses_before_collection() {
    let catalog = || {
        Program::compile_large_collection(
            &[(
                "point",
                "emit(new Uint8Array([large.byteLength === 4194304, m.get(1)]));",
            )],
            TAG,
            "globalThis.m = new Map([[1, 7]]); globalThis.large = new ArrayBuffer(4194304);",
        )
        .unwrap()
    };
    let store = MemoryStore::new_collection_publication();
    let mut machine =
        DeliveryMachine::create_indexed(store, catalog(), Limits::default(), b"chunk limit")
            .unwrap();
    let store = machine.into_store();
    let manifest = store.manifest().unwrap();
    assert!(manifest.chunk_len > ironhorse_vm::NATIVE_COLLECTION_MAX_CHUNK_BYTES as u64);
    assert!(manifest.slot_count < 65_536);
    let mut machine = DeliveryMachine::resume_indexed(store, catalog(), Limits::default()).unwrap();
    assert_geometry_refusal(&mut machine, 1);
    machine.deliver(1, "point", FUEL).unwrap();
    publish(&mut machine, 1, 1, &[&[1, 7]]);
}

fn minimal_collection_catalog(large: bool) -> Program {
    let scripts = &[("point", "emit(new Uint8Array([m.get(1)]));")];
    let initializer = "globalThis.m = new Map([[1, 7]]);";
    if large {
        Program::compile_large_collection(scripts, TAG, initializer).unwrap()
    } else {
        Program::compile_collection(scripts, TAG, initializer).unwrap()
    }
}

#[test]
fn large_collection_identical_catalog_cross_open_refuses() {
    let old = minimal_collection_catalog(false).profile();
    let new = minimal_collection_catalog(true).profile();
    assert_ne!(
        old, new,
        "identical bytecode and input limits have separate profiles"
    );
    let dir = tempfile::tempdir().unwrap();
    for (large, profile, other) in [(false, old, new), (true, new, old)] {
        let catalog = || minimal_collection_catalog(large);
        let mut machine = DeliveryMachine::create_indexed(
            MemoryStore::new_collection_publication(),
            catalog(),
            Limits::default(),
            b"identity",
        )
        .unwrap();
        machine.deliver(1, "point", FUEL).unwrap();
        publish(&mut machine, 1, 1, &[&[7]]);
        assert!(matches!(
            DeliveryMachine::resume_indexed(
                machine.into_store(),
                minimal_collection_catalog(!large),
                Limits::default(),
            ),
            Err(Error::Store(StoreError::Unsupported(
                "incompatible native publication profile"
            )))
        ));

        let path = dir.path().join(if large { "large.db" } else { "small.db" });
        let mut machine = DeliveryMachine::create_indexed(
            SqliteHeapStore::create_collection_publication(&path, profile).unwrap(),
            catalog(),
            Limits::default(),
            b"identity",
        )
        .unwrap();
        machine.deliver(1, "point", FUEL).unwrap();
        publish(&mut machine, 1, 1, &[&[7]]);
        let expected = machine.committed().unwrap();
        machine.into_store().close().unwrap();
        assert!(matches!(
            SqliteHeapStore::open_collection_publication(&path, other),
            Err(StoreError::Snapshot(
                SnapshotError::SignatureMismatch { .. }
            ))
        ));
        let machine = DeliveryMachine::resume_indexed(
            SqliteHeapStore::open_collection_publication(&path, profile).unwrap(),
            catalog(),
            Limits::default(),
        )
        .unwrap();
        assert_eq!(machine.committed().unwrap(), expected);
    }
}

#[test]
fn large_collection_exact_host_recovery_admission() {
    for (large, component) in [(false, 1_116_708_536_320), (true, 373_837_906_318_696)] {
        let fresh = |max_recovery_work| {
            DeliveryMachine::create_indexed(
                MemoryStore::new_collection_publication(),
                minimal_collection_catalog(large),
                Limits {
                    max_recovery_work,
                    ..Limits::default()
                },
                b"host work boundary",
            )
            .unwrap()
        };
        let mut reference = fresh(Limits::default().max_recovery_work);
        let pre_collection = reference.usage().recovery_reserve + component;
        let receipt = reference.collect(1, FUEL).unwrap();
        let complete = reference.usage().recovery_reserve;
        assert!(complete > pre_collection);
        for (budget, expected) in [
            (pre_collection - 1, "collection replay work"),
            (pre_collection, "extended recovery work"),
            (complete - 1, "extended recovery work"),
        ] {
            let mut limited = fresh(budget);
            let predecessor = limited.committed().unwrap();
            assert!(
                matches!(
                    limited.collect(1, FUEL),
                    Err(Error::Capacity(reason)) if reason == expected
                ),
                "catalog large={large} work={budget}, expected {expected}"
            );
            assert_eq!(limited.committed().unwrap(), predecessor);
            assert_eq!(limited.usage().inputs, 0);
            let mut resumed = DeliveryMachine::resume_indexed(
                limited.into_store(),
                minimal_collection_catalog(large),
                Limits {
                    max_recovery_work: budget,
                    ..Limits::default()
                },
            )
            .unwrap();
            assert_eq!(resumed.committed().unwrap(), predecessor);
            resumed.deliver(1, "point", FUEL).unwrap();
            publish(&mut resumed, 1, 1, &[&[7]]);
        }

        let mut exact = fresh(complete);
        assert_eq!(exact.collect(1, FUEL).unwrap(), receipt);
        assert_eq!(exact.usage().recovery_reserve, complete);
        assert_eq!(exact.usage().output_records, 0);
        publish(&mut exact, 1, 1, &[]);
        exact.deliver(2, "point", FUEL).unwrap();
        publish(&mut exact, 2, 2, &[&[7]]);
        println!("catalog large={large}: collection-only={component} pre-stage={pre_collection} complete={complete} receipt={receipt:?}");
    }
}

#[test]
#[ignore = "explicit million-entry uninterrupted memory control, use a release build"]
fn large_collection_million_memory_uninterrupted() {
    let mut machine = DeliveryMachine::create_indexed(
        MemoryStore::new_collection_publication(),
        large_program(1_000_000),
        Limits::default(),
        b"combined seed",
    )
    .unwrap();
    assert!(effects(&machine).is_empty());
    let point = machine.deliver(1, "point", 10_000).unwrap();
    publish(&mut machine, 1, 1, &[BEFORE]);
    let a = machine.deliver(2, "A", 12_000).unwrap();
    let b = machine.deliver(3, "B", 50_000).unwrap();
    machine = normal_ab(machine);
    let collected = machine.collect(4, 6_000_000).unwrap();
    assert_eq!(machine.usage().output_records, 0);
    let ab_effects = [BEFORE, A, B, AWAIT, REACTION];
    publish(&mut machine, 3, 4, &ab_effects);
    let after = machine.deliver(5, "after", 50_000).unwrap();
    publish(&mut machine, 4, 5, &[BEFORE, A, B, AWAIT, REACTION, AFTER]);
    let final_effects = [
        BEFORE,
        A,
        B,
        AWAIT,
        REACTION,
        AFTER,
        FINALIZER,
        FINALIZER_REACTION,
    ];
    let notify = machine.notify_finalizations(6, 100_000).unwrap();
    publish(&mut machine, 5, 6, &final_effects);
    let duplicate = machine.notify_finalizations(7, 100_001).unwrap();
    publish(&mut machine, 6, 7, &final_effects);
    let receipts = [point, a, b, collected, after, notify, duplicate];
    assert_eq!(receipt_prices(&receipts), LARGE_MILLION_RECEIPTS);
    println!("million uninterrupted MemoryStore receipts {receipts:?}");

    machine.deliver(8, "retire", 100_003).unwrap();
    publish(&mut machine, 7, 8, &final_effects);
    let after_retire = machine.deliver(9, "after", 100_002).unwrap();
    assert_eq!((after_retire.raw, after_retire.whole), EXPECTED_RECEIPTS[8]);
    let expected = [final_effects.as_slice(), &[AFTER]].concat();
    publish(&mut machine, 8, 9, &expected);
}

#[test]
fn large_collection_ephemeron_late_owner_then_retirement() {
    let catalog = || {
        Program::compile_large_collection(
            &[
                ("live", "const value = weakValue.deref(); const owner = box.get(boxKey); emit(new Uint8Array([value === owner.get(mapKey), value.tag]));"),
                ("drop", "globalThis.boxKey = null; 0;"),
                ("dead", "emit(new Uint8Array([weakValue.deref() === undefined]));"),
            ],
            TAG,
            r#"
                globalThis.box = new WeakMap();
                globalThis.boxKey = {};
                (() => {
                    const owner = new Map();
                    globalThis.mapKey = {};
                    const value = {tag: 93};
                    owner.set(mapKey, value);
                    globalThis.weakValue = new WeakRef(value);
                    box.set(boxKey, owner);
                })();
            "#,
        ).unwrap()
    };
    let mut machine = DeliveryMachine::create_indexed(
        MemoryStore::new_collection_publication(),
        catalog(),
        Limits::default(),
        b"ephemeron",
    )
    .unwrap();
    let live = machine.collect(1, FUEL).unwrap();
    publish(&mut machine, 1, 1, &[]);
    let store = machine.into_store();
    assert_eq!(store.mutable_map_directory().unwrap().0[0].count, 1);
    let mut machine = DeliveryMachine::resume_indexed(store, catalog(), Limits::default()).unwrap();
    machine.deliver(2, "live", FUEL).unwrap();
    machine.deliver(3, "drop", FUEL).unwrap();
    publish(&mut machine, 2, 3, &[&[1, 93]]);

    let dead = machine.collect(4, FUEL).unwrap();
    assert!(dead.raw < live.raw);
    publish(&mut machine, 3, 4, &[&[1, 93]]);
    let store = machine.into_store();
    assert!(store.mutable_map_directory().unwrap().0.is_empty());
    let mut machine = DeliveryMachine::resume_indexed(store, catalog(), Limits::default()).unwrap();
    machine.deliver(5, "dead", FUEL).unwrap();
    publish(&mut machine, 4, 5, &[&[1, 93], &[1]]);
}
