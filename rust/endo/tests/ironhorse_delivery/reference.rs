//! Real close/reopen on SQLite and the same guest program in the resident oracle.
use super::{
    reference_checks, DeliveryMachine, Fixture, Harness, HeapStore, Limits, MemoryStore, Program,
    SqliteHeapStore,
};
use std::path::Path;

const SEED: &str = r#""use strict";
globalThis.k = { id: 1 };
globalThis.twin = { id: 1 };
globalThis.v = { marker: 41 };
globalThis.m = new Map([[k, v], [1, v], [twin, undefined]]);"#;

fn catalog() -> Program {
    Program::compile_reference(&reference_checks::scripts(), 7, SEED).unwrap()
}

fn indexed<S: HeapStore + 'static>(store: S, reopen: impl Fn(S) -> S + 'static) -> Fixture<S> {
    let vm = DeliveryMachine::create_indexed(store, catalog(), Limits::default(), b"").unwrap();
    Fixture {
        machine: Some(vm),
        next: 1,
        reattach: Box::new(move |store| {
            DeliveryMachine::resume_indexed(reopen(store), catalog(), Limits::default()).unwrap()
        }),
        inputs: vec![],
    }
}

fn sqlite(path: &Path) -> Fixture<SqliteHeapStore> {
    let profile = catalog().profile();
    let db = SqliteHeapStore::create_reference_publication(path, profile).unwrap();
    let path = path.to_owned();
    indexed(db, move |store| {
        drop(store);
        SqliteHeapStore::open_reference_publication(&path, profile).unwrap()
    })
}

macro_rules! paired {
    ($case:ident) => {
        #[test]
        fn $case() {
            let mut resident = indexed(MemoryStore::new_reference_publication(), |s| s);
            reference_checks::$case(&mut resident);
            let dir = tempfile::tempdir().unwrap();
            let mut indexed = sqlite(&dir.path().join("history.sqlite"));
            reference_checks::$case(&mut indexed);
            assert!(!resident.inputs.is_empty());
            assert_eq!(resident.inputs, indexed.inputs);
        }
    };
}

paired!(identity_and_presence);
paired!(cycles_and_fresh_objects);
paired!(ordered_reference_edits);
paired!(no_key_coercion);
paired!(failed_suffix_retry);
paired!(aborted_references);

#[test]
fn reject_wrong_mode() {
    let cursor = || Program::compile_cursor(&reference_checks::scripts(), 7, SEED).unwrap();
    assert_ne!(catalog().profile(), cursor().profile());
    let wrong = |store, program| {
        assert!(matches!(
            DeliveryMachine::create_indexed(store, program, Limits::default(), b""),
            Err(super::Error::Rejected("wrong Map publication mode"))
        ));
    };
    wrong(MemoryStore::new_cursor_publication(), catalog());
    wrong(MemoryStore::new_reference_publication(), cursor());
    let store = indexed(MemoryStore::new_reference_publication(), |s| s)
        .machine
        .unwrap()
        .into_store();
    assert!(matches!(
        DeliveryMachine::resume_indexed(store, cursor(), Limits::default()),
        Err(super::Error::Rejected("wrong Map publication mode"))
    ));
}

#[cfg(feature = "publication-test-hooks")]
#[test]
fn lost_ack_keeps_identity_and_batch() {
    use ironhorse_snapshot::{publication::Reconciliation, StoreError};
    use ironhorse_store_sqlite::set_publication_test_hook;
    let dir = tempfile::tempdir().unwrap();
    let mut h = sqlite(&dir.path().join("reconcile.db"));
    h.vm().deliver(1, "cycle_write", 100_000).unwrap();
    set_publication_test_hook(|committed| {
        if committed {
            return Err(StoreError::Io("reply lost".into()));
        }
        Ok(())
    });
    let result = h.vm().publish([80; 16], b"A");
    set_publication_test_hook(|_| Ok(()));
    assert!(matches!(result, Err(super::Error::Unresolved)));
    assert!(matches!(
        h.vm().deliver(2, "cycle_read", 100_000),
        Err(super::Error::Unresolved)
    ));
    assert_eq!(h.vm().reconcile(true).unwrap(), Reconciliation::Committed);
    assert_eq!(h.state().pending.len(), 1);
    h.reopen();
    h.vm().deliver(2, "cycle_read", 100_000).unwrap();
    h.publish(b"B");
    h.reopen();
    let state = h.state();
    assert_eq!(state.frontier, 2);
    assert_eq!(state.pending.len(), 2);
    assert_eq!(state.pending[0].2, [1, 1]);
    assert_eq!(state.pending[1].2, [5, 52, 1, 1, 1, 1]);
}

#[test]
fn recovery_projection_boundary() {
    // The same primitive lookup must reserve two additional checks per
    // possible probe in R1, without changing its guest fuel receipt.
    let seed = "globalThis.m = new Map([[1, 7]]);";
    let entries = [("lookup", "emit(new Uint8Array([m.get(1)]));")];
    let measure = |store, program| {
        let mut m =
            DeliveryMachine::create_indexed(store, program, Limits::default(), b"").unwrap();
        let receipt = m.deliver(1, "lookup", 100_000).unwrap();
        let reserve = m.usage().recovery_reserve;
        assert!(matches!(
            m.deliver(2, "lookup", 1),
            Err(super::Error::Fuel { .. })
        ));
        let usage = m.usage();
        let probes = usage
            .replay_dispatches
            .max(usage.replay_gross_raw.div_ceil(16_384));
        (receipt, probes, reserve)
    };
    let (cursor, probes, base) = measure(
        MemoryStore::new_cursor_publication(),
        Program::compile_cursor(&entries, 7, seed).unwrap(),
    );
    assert!(probes > 0);
    assert_eq!(
        measure(
            MemoryStore::new_reference_publication(),
            Program::compile_reference(&entries, 7, seed).unwrap()
        ),
        (cursor, probes, base + 2 * 512 * probes)
    );

    let fresh = |limits| {
        DeliveryMachine::create_indexed(
            MemoryStore::new_reference_publication(),
            catalog(),
            limits,
            b"",
        )
        .unwrap()
    };
    let mut probe = fresh(Limits::default());
    let receipt = probe.deliver(1, "cycle_write", 100_000).unwrap();
    let reserve = probe.usage().recovery_reserve;
    for work in [reserve - 1, reserve] {
        let mut m = fresh(Limits {
            max_recovery_work: work,
            ..Limits::default()
        });
        let result = m.deliver(1, "cycle_write", 100_000);
        if work < reserve {
            assert!(matches!(
                result,
                Err(super::Error::Capacity("extended recovery work"))
            ));
            assert_eq!(m.usage().inputs, 0);
        } else {
            assert_eq!(result.unwrap(), receipt);
            assert!(matches!(
                m.deliver(2, "cycle_read", 1),
                Err(super::Error::Fuel { .. })
            ));
            assert_eq!(m.usage().recovery_spent, reserve);
            assert_eq!(m.usage().replay_executions, 1);
            assert_eq!(m.usage().replay_raw, u128::from(receipt.raw));
        }
        assert_eq!(m.committed().unwrap().frontier, 0);
    }
}

// A property slot can become an instance after publication. Validate against
// the resulting free set, and prove this exercised reuse by inspecting the DB.
#[test]
fn reused_property_slot_and_proxy_identity() {
    use ironhorse_vm::Payload;
    use rusqlite::Connection;
    let program = || {
        Program::compile_reference(
            &[
                (
                    "free",
                    r#"{
                globalThis.container = {};
                let i;
                for (i = 0; i < 64; ++i) container["item" + i] = 1;
                for (i = 0; i < 64; ++i) delete container["item" + i];
            }"#,
                ),
                (
                    "put",
                    r#"{
                globalThis.target = {};
                globalThis.calls = 0;
                globalThis.proxy = new Proxy(target, {
                    get() { ++globalThis.calls; throw 1; },
                    getPrototypeOf() { ++globalThis.calls; throw 2; }
                });
                m.set(target, proxy);
                m.set(proxy, target);
                m.set(globalThis, m);
                emit(new Uint8Array([calls, m.get(target) === proxy, m.get(proxy) === target]));
            }"#,
                ),
                (
                    "read",
                    r#"{
                emit(new Uint8Array([m.has(target), m.has(proxy), m.get(proxy) === target,
                    m.get(target) === proxy, m.get(globalThis) === m, calls]));
            }"#,
                ),
            ],
            7,
            SEED,
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reuse.sqlite");
    let profile = program().profile();
    let fresh = SqliteHeapStore::create_reference_publication(&path, profile).unwrap();
    let resume = || {
        let db = SqliteHeapStore::open_reference_publication(&path, profile).unwrap();
        DeliveryMachine::resume_indexed(db, program(), Limits::default()).unwrap()
    };
    let mut h = DeliveryMachine::create_indexed(fresh, program(), Limits::default(), b"").unwrap();
    h.deliver(1, "free", 1_000_000).unwrap();
    h.publish([1; 16], b"free").unwrap();
    drop(h);
    let free = {
        let db = Connection::open(&path).unwrap();
        let mut stmt = db.prepare("SELECT slot FROM trial_free_slot").unwrap();
        let slots = stmt.query_map([], |row| row.get::<_, u32>(0)).unwrap();
        slots.collect::<Result<Vec<_>, _>>().unwrap()
    };
    assert!(!free.is_empty());
    let mut h = resume();
    let first = h.deliver(2, "put", 1_000_000).unwrap();
    h.abort().unwrap();
    assert_eq!(h.deliver(2, "put", 1_000_000).unwrap(), first);
    h.publish([2; 16], b"put").unwrap();
    assert_eq!(
        h.committed().unwrap().pending[0].effects[0].bytes,
        [0, 1, 1]
    );
    drop(h);
    {
        let db = Connection::open(&path).unwrap();
        let key: Vec<u8> = db
            .query_row(
                "SELECT key_slot FROM mutable_map_row WHERE ordinal=3",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let Payload::Reference(index) = ironhorse_snapshot::decode_slot(&key).unwrap().value else {
            panic!("target is not a reference")
        };
        assert!(free.contains(&index.0));
    }
    let mut h = resume();
    h.deliver(3, "read", 1_000_000).unwrap();
    h.publish([3; 16], b"read").unwrap();
    assert_eq!(
        h.committed().unwrap().pending[1].effects[0].bytes,
        [1, 1, 1, 1, 1, 0]
    );
}

// A valid inline reference can name a slot whose committed kind is no
// longer an instance. A failed next() must leave the durable cursor intact.
#[test]
fn selected_locator_fault_preserves_cursor() {
    use ironhorse_vm::{Kind, Payload};
    use rusqlite::Connection;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fault.db");
    let mut h = sqlite(&path);
    h.vm().deliver(1, "retry_a", 100_000).unwrap();
    h.publish(b"active");
    let before = h.vm().committed().unwrap();
    drop(h);
    let db = Connection::open(&path).unwrap();
    let bytes: Vec<u8> = db
        .query_row(
            "SELECT value_slot FROM mutable_map_row WHERE ordinal=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let Payload::Reference(value) = ironhorse_snapshot::decode_slot(&bytes).unwrap().value else {
        panic!("expected the second entry to reference v")
    };
    let change_kind = |db: &Connection, kind: Kind| {
        assert_eq!(
            db.execute(
                "UPDATE trial_slot_record SET kind=? WHERE slot=?",
                rusqlite::params![kind as u8, value.0]
            )
            .unwrap(),
            1
        );
    };
    change_kind(&db, Kind::Integer);
    drop(db);
    let resume = || {
        let db = SqliteHeapStore::open_reference_publication(&path, catalog().profile()).unwrap();
        DeliveryMachine::resume_indexed(db, catalog(), Limits::default()).unwrap()
    };
    let mut m = resume();
    let fault = m.deliver(2, "retry_b", 1_000_000);
    assert!(
        matches!(
            fault,
            Err(super::Error::Store(_) | super::Error::Engine("mutable-map:invalid-source"))
        ),
        "{fault:?}"
    );
    assert_eq!(m.committed().unwrap(), before);
    assert_eq!(m.usage().inputs, 0);
    drop(m);
    change_kind(&Connection::open(&path).unwrap(), Kind::Instance);
    let mut m = resume();
    m.deliver(2, "retry_b", 1_000_000).unwrap();
    m.publish([2; 16], b"repaired").unwrap();
    let state = m.committed().unwrap();
    assert_eq!(state.pending.len(), 2);
    assert_eq!(state.pending[1].effects[0].bytes, [1, 41, 81]);
    assert_eq!(state.pending[1].effects[1].bytes, [82]);
}
