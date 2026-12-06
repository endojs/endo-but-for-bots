//! Single-owner binding, staged deltas and restart through native Map dispatch.
#![forbid(unsafe_code)]

mod common;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{
    begin_store_session, catch_store_fault, checkpoint_to_store, full_collect,
    resume_from_store_lazy, StoreSession,
};
use ironhorse_snapshot::{store_to_image, HeapStore, Signature, StoreError};
use ironhorse_store_sqlite::{trial_map::trial_signature, SqliteHeapStore};
use ironhorse_vm::{parse_symbols, Interp};

type Backing = Rc<RefCell<SqliteHeapStore>>;

fn seed(path: &Path) {
    let vm = initialize(
        "lockdown(); var k = { id: 1 }, alias = { marker: 77 }, m = new Map();
         m.set(k, alias); m.set(NaN, 4); m.set(-0, undefined);
         for (let i = 1; i <= 1024; ++i) m.set(i, { marker: i });
         m.set(globalThis, globalThis);",
    );
    seed_trial(path, vm, 1028);
}

fn initialize(source: &str) -> Interp {
    let (code, names) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols(&names));
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    vm
}

fn seed_trial(path: &Path, vm: Interp, entries: usize) {
    let sig = Signature::new("m4-session-seed");
    let mut store = SqliteHeapStore::open(path).unwrap();
    drop(
        begin_store_session(vm, &sig, &mut store)
            .map_err(|(_, e)| e)
            .unwrap(),
    );
    store.close().unwrap();
    let mut store = SqliteHeapStore::open(path).unwrap();
    assert_eq!(store.convert_trial_maps(&sig).unwrap(), entries);
    store.close().unwrap();
}

fn open(path: &Path) -> (Backing, StoreSession) {
    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_trial_maps(path).unwrap(),
    ));
    let session = resume_from_store_lazy(store.clone(), &trial_signature()).unwrap();
    (store, session)
}

fn run(session: &mut StoreSession, source: &str, expected: &str) {
    run_machine(
        session.machine_mut(),
        &format!("var m, k, alias; {source}"),
        expected,
    );
}

fn run_machine(vm: &mut Interp, source: &str, expected: &str) {
    let (code, names) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    let out = catch_store_fault(|| {
        let linked = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
        Ok(vm.run(&linked))
    })
    .unwrap();
    assert!(out.completed, "{:?}", out.halt);
    assert_eq!(out.result, expected);
}

fn checkpoint(store: &Backing, session: &mut StoreSession) -> Result<(), StoreError> {
    catch_store_fault(|| checkpoint_to_store(session, &trial_signature(), &mut *store.borrow_mut()))
        .map(|_| ())
}

#[test]
fn a_second_attachment_or_equal_token_copy_cannot_share_a_live_session() {
    let dir = common::TempDir::new("m4-lease");
    let path = dir.join("original");
    let second = dir.join("copy");
    seed(&path);
    std::fs::copy(&path, &second).unwrap();
    let (store, mut session) = open(&path);
    assert!(matches!(
        resume_from_store_lazy(store.clone(), &trial_signature()),
        Err(StoreError::Unsupported("indexed store is already attached"))
    ));
    assert!(matches!(
        store_to_image(&*store.borrow()),
        Err(StoreError::Unsupported(_))
    ));
    let other = SqliteHeapStore::open_trial_maps(&second).unwrap();
    assert_eq!(
        other.manifest().unwrap(),
        store.borrow().manifest().unwrap()
    );
    assert!(matches!(
        full_collect(&mut session, &other),
        Err(StoreError::Unsupported(_))
    ));
    drop(session);
    let mut next = resume_from_store_lazy(store, &trial_signature()).unwrap();
    run(&mut next, "m.get(k) === alias", "true");
}

#[test]
fn same_value_zero_and_identity_survive_cold_resume() {
    let dir = common::TempDir::new("m4-equivalence");
    let path = dir.join("indexed");
    seed(&path);
    let (store, mut session) = open(&path);
    run(
        &mut session,
        "m.get(k) === alias && !m.has({id: 1}) && m.has(+0) && m.get(+0) === undefined
         && m.get(0 / 0) === 4 && m.get(1024).marker === 1024 && m.size === 1028
         && m.get(globalThis) === globalThis",
        "true",
    );
    assert_eq!(session.machine().trial_map_searches(), 7);
    assert_eq!(store.borrow().trial_read_counts().key_reads, 7);
    assert!(!session.machine().has_trial_map_edits());
}

#[test]
fn collector_refuses_unpublished_indexed_replacement() {
    let dir = common::TempDir::new("m4-unpublished");
    let path = dir.join("indexed");
    seed(&path);
    let (store, mut session) = open(&path);
    run(&mut session, "m.set(NaN, 99); m.get(NaN)", "99");
    assert!(session.machine().has_trial_map_edits());
    assert!(matches!(
        full_collect(&mut session, &*store.borrow()),
        Err(StoreError::Unsupported(
            "checkpoint indexed edits before collection"
        ))
    ));
    drop(session);
    let mut session = resume_from_store_lazy(store, &trial_signature()).unwrap();
    run(&mut session, "m.get(NaN)", "4");
}

#[test]
fn collector_traces_current_indexed_edges_after_cold_reopen() {
    const INITIAL: &str = "
        lockdown();
        var m = new Map(), k = { id: 1 }, old = { marker: 77 };
        var log = '', keyRef = new WeakRef(k), oldRef = new WeakRef(old), currentRef;
        var registry = new FinalizationRegistry(held => { log += held; });
        registry.register(old, 'old');
        m.set(k, old);
        old = undefined;
    ";
    const REPLACE: &str = "
        var m, k, registry, currentRef;
        {
            let value = { marker: 77 };
            currentRef = new WeakRef(value);
            registry.register(value, 'current');
            m.set(k, value);
        }
        k = undefined;
        m.size
    ";
    const PROBE: &str = "
        var m, keyRef, oldRef, currentRef, log;
        const [key, value] = m.entries().next().value;
        [oldRef.deref() === undefined, keyRef.deref() === key, key.id,
         currentRef.deref() === value, value.marker, log].join(':')
    ";

    let dir = common::TempDir::new("m4-collect-current");
    let path = dir.join("indexed");
    seed_trial(&path, initialize(INITIAL), 1);
    {
        let (store, mut session) = open(&path);
        run_machine(session.machine_mut(), REPLACE, "1");
        checkpoint(&store, &mut session).unwrap();
    }
    let (store, mut session) = open(&path);
    let mut resident = initialize(INITIAL);
    run_machine(&mut resident, REPLACE, "1");

    assert_eq!(store.borrow().trial_read_counts().trace_rows, 0);
    catch_store_fault(|| full_collect(&mut session, &*store.borrow())).unwrap();
    assert_eq!(store.borrow().trial_read_counts().trace_rows, 1);
    resident.collect_garbage().unwrap();
    for machine in [session.machine_mut(), &mut resident] {
        assert!(machine.finalization_cleanup_pending());
        assert_eq!(machine.global_string("log").as_deref(), Some(""));
        let outcome = machine.notify_finalizations();
        assert!(outcome.completed, "{:?}", outcome.halt);
        assert!(!machine.finalization_cleanup_pending());
        run_machine(machine, PROBE, "true:true:1:true:77:old");
    }
}

#[test]
fn replacement_append_and_iterator_progress_commit_together_or_rewind() {
    let dir = common::TempDir::new("m4-carry");
    let path = dir.join("indexed");
    seed(&path);
    {
        let (store, mut session) = open(&path);
        run(
            &mut session,
            "var cursor = m.values(); cursor.next().value === alias",
            "true",
        );
        checkpoint(&store, &mut session).unwrap();
    }
    {
        let (store, mut session) = open(&path);
        let before = store.borrow().manifest().unwrap();
        run(
            &mut session,
            "var cursor; m.set(NaN, 91); m.set(2048, alias); cursor.next().value",
            "91",
        );
        store.borrow().arm_trial_commit_failure().unwrap();
        assert!(checkpoint(&store, &mut session).is_err());
        assert_eq!(store.borrow().manifest().unwrap(), before);
        assert!(session.machine().has_trial_map_edits());
        store.borrow().disarm_trial_commit_failure().unwrap();
        checkpoint(&store, &mut session).unwrap();
        assert!(!session.machine().has_trial_map_edits());
    }
    let (_store, mut session) = open(&path);
    run(
        &mut session,
        "var cursor; const n = cursor.next(); !n.done && n.value === undefined &&
         m.size === 1029 && m.get(NaN) === 91 && m.get(2048) === alias",
        "true",
    );
}

#[test]
fn a_corrupt_selected_marker_refuses_instead_of_becoming_a_miss() {
    let dir = common::TempDir::new("m4-cold-damage");
    let path = dir.join("indexed");
    seed(&path);
    let index = {
        let store = SqliteHeapStore::open_trial_maps(&path).unwrap();
        let header = store.trial_map_headers().unwrap()[0];
        let value = store.trial_map_by_ordinal(header.owner, 18).unwrap().value;
        let ironhorse_vm::Payload::Reference(index) = value.value else {
            panic!("marker")
        };
        store.close().unwrap();
        index.0
    };
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        let mut bytes: Vec<u8> = db
            .query_row(
                "SELECT bytes FROM trial_slot_record WHERE slot=?1",
                [index],
                |row| row.get(0),
            )
            .unwrap();
        bytes[4..8].copy_from_slice(&(u32::MAX - 1).to_be_bytes());
        db.execute(
            "UPDATE trial_slot_record SET bytes=?1 WHERE slot=?2",
            rusqlite::params![bytes, index],
        )
        .unwrap();
    }
    let (_store, mut session) = open(&path);
    run(&mut session, "m.get(1).marker", "1");
    // The first numeric loop key is ordinal 3.
    let (code, names) = compile_atoms_goal("var m; m.get(16).marker", Goal::Script, true).unwrap();
    let vm = session.machine_mut();
    let code = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
    let outcome = catch_store_fault(|| Ok(vm.run(&code)));
    assert!(matches!(
        outcome,
        Err(StoreError::Snapshot(
            ironhorse_snapshot::SnapshotError::Corrupt("holds an out-of-arena reference")
        ))
    ));
}
