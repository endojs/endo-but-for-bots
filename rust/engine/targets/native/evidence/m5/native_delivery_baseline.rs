use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use std::path::Path;

const FUEL: u64 = 1_000_000_000;
const TAG: u32 = 7;
const CONTROLS: &[(&str, &str)] = &[
    (
        "seed",
        r#"
        globalThis.home = 90;
        globalThis.state = (() => {
            function counter() { let cell = 0; return { inc: () => ++cell, read: () => cell }; }
            const shared = counter();
            const isolated = counter();
            let fulfill, reject;
            const gate = new Promise((resolve, fail) => { fulfill = resolve; reject = fail; });
            const result = (async () => {
                try { await gate; shared.inc(); emit(new Uint8Array([11])); return 21; }
                catch (e) { shared.inc(); emit(new Uint8Array([12])); return 22; }
                finally { emit(new Uint8Array([13])); }
            })();
            result.then(value => emit(new Uint8Array([value])));
            return { shared, isolated, alias: shared.inc, result, resultAlias: result, fulfill, reject };
        })();
        state.alias();
        0;
    "#,
    ),
    (
        "fulfill",
        r#"
        Promise.resolve().then(() => emit(new Uint8Array([1])));
        state.fulfill(5);
        Promise.resolve().then(() => emit(new Uint8Array([2])));
        0;
    "#,
    ),
    (
        "reject",
        r#"
        Promise.resolve().then(() => emit(new Uint8Array([1])));
        state.reject(22);
        Promise.resolve().then(() => emit(new Uint8Array([2])));
        0;
    "#,
    ),
    (
        "observe",
        r#"
        emit(new Uint8Array([
            state.shared.read(), state.isolated.read(), home,
            state.alias === state.shared.inc, state.result === state.resultAlias,
        ]));
        0;
    "#,
    ),
];

const CHILD_PROBE: &str = r#"
    globalThis.home = 90;
    const child = new Compartment({ __options__: true, globals: { home: 7, emit } });
    globalThis.read = child.evaluate("(function () { return globalThis.home; })");
    emit(new Uint8Array([read(), home]));
"#;

fn assert_child_refusal<S: HeapStore>(mut machine: DeliveryMachine<S>) {
    let before = machine.committed().unwrap();
    let refusal = machine.deliver(1, "seed", FUEL).unwrap_err();
    eprintln!("cross-compartment public refusal: {refusal:?}");
    assert!(matches!(refusal, Error::Engine("native delivery failed")));
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.committed().unwrap(), before);
}

#[test]
fn genuine_guest_compartment_seed_refuses_before_publication() {
    let entries = [("seed", CHILD_PROBE)];
    let program = Program::compile(&entries, TAG).unwrap();
    assert_child_refusal(
        DeliveryMachine::create(MemoryStore::new(), program, Limits::default(), b"").unwrap(),
    );
    let dir = tempfile::tempdir().unwrap();
    let program =
        Program::compile_reference(&entries, TAG, "globalThis.kept = new Map([[1, 1]]); 0;")
            .unwrap();
    let store = SqliteHeapStore::create_reference_publication(
        dir.path().join("ref.sqlite"),
        program.profile(),
    )
    .unwrap();
    assert_child_refusal(
        DeliveryMachine::create_indexed(store, program, Limits::default(), b"").unwrap(),
    );
}

fn receipts_and_effects<S: HeapStore>(
    mut machine: DeliveryMachine<S>,
    settle: &str,
) -> ((u64, u64), (u64, u64), Vec<Vec<u8>>) {
    let resume = machine.deliver(2, settle, FUEL).unwrap();
    let observe = machine.deliver(3, "observe", FUEL).unwrap();
    machine.publish([2; 16], b"settle and observe").unwrap();
    let snapshot = machine.committed().unwrap();
    assert_eq!(snapshot.frontier, 3);
    (
        (resume.raw, resume.whole),
        (observe.raw, observe.whole),
        snapshot
            .pending
            .into_iter()
            .flat_map(|batch| batch.effects)
            .map(|effect| {
                assert_eq!(effect.tag, TAG);
                effect.bytes
            })
            .collect(),
    )
}

fn seed<S: HeapStore>(mut machine: DeliveryMachine<S>, publish: bool) -> DeliveryMachine<S> {
    let receipt = machine.deliver(1, "seed", FUEL).unwrap();
    assert!(receipt.raw > 0);
    assert_eq!(machine.usage().output_records, 0);
    if publish {
        machine.publish([1; 16], b"pending").unwrap();
        let pending = machine.committed().unwrap();
        assert_eq!(pending.frontier, 1);
        assert!(pending.pending.is_empty());
    }
    machine
}

fn sqlite_program() -> Program {
    Program::compile_reference(CONTROLS, TAG, "globalThis.kept = new Map([[1, 1]]); 0;").unwrap()
}

fn sqlite(path: &Path) -> DeliveryMachine<SqliteHeapStore> {
    let program = sqlite_program();
    let store = SqliteHeapStore::create_reference_publication(path, program.profile()).unwrap();
    DeliveryMachine::create_indexed(store, program, Limits::default(), b"").unwrap()
}

#[test]
fn same_compartment_control_matches_unpublished_published_and_reopened() {
    let dir = tempfile::tempdir().unwrap();
    for (settle, branch, result) in [("fulfill", 11, 21), ("reject", 12, 22)] {
        let path = dir.path().join(format!("{settle}-unpublished.sqlite"));
        let uninterrupted = receipts_and_effects(seed(sqlite(&path), false), settle);
        let path = dir.path().join(format!("{settle}-published.sqlite"));
        assert_eq!(
            receipts_and_effects(seed(sqlite(&path), true), settle),
            uninterrupted
        );
        let path = dir.path().join(format!("{settle}-reopen.sqlite"));
        drop(seed(sqlite(&path), true));
        let program = sqlite_program();
        let store = SqliteHeapStore::open_reference_publication(&path, program.profile()).unwrap();
        let resumed = DeliveryMachine::resume_indexed(store, program, Limits::default()).unwrap();
        assert_eq!(receipts_and_effects(resumed, settle), uninterrupted);
        assert_eq!(
            uninterrupted.2,
            [
                vec![1],
                vec![branch],
                vec![13],
                vec![2],
                vec![result],
                vec![2, 0, 90, 1, 1]
            ]
        );
        eprintln!("{settle}: {uninterrupted:?}");
    }
}
