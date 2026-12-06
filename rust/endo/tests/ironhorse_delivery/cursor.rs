//! Real close/reopen on SQLite and the same guest program in the resident oracle.
use super::{
    cursor_checks, DeliveryMachine, Fixture, Harness, HeapStore, Limits, MemoryStore, Program,
    SqliteHeapStore,
};
use std::path::Path;

const SEED: &str = r#""use strict";
globalThis.m = new Map([[1,11],[2,22],[3,33]]);"#;

fn catalog() -> Program {
    Program::compile_cursor(&cursor_checks::scripts(), 7, SEED).unwrap()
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
    let db = SqliteHeapStore::create_cursor_publication(path, profile).unwrap();
    let path = path.to_owned();
    indexed(db, move |store| {
        drop(store);
        SqliteHeapStore::open_cursor_publication(&path, profile).unwrap()
    })
}

macro_rules! paired {
    ($case:ident) => {
        #[test]
        fn $case() {
            let mut resident = indexed(MemoryStore::new_cursor_publication(), |s| s);
            cursor_checks::$case(&mut resident);
            let dir = tempfile::tempdir().unwrap();
            let mut indexed = sqlite(&dir.path().join("history.sqlite"));
            cursor_checks::$case(&mut indexed);
            assert!(!resident.inputs.is_empty());
            assert_eq!(resident.inputs, indexed.inputs);
        }
    };
}

paired!(ordered_edits);
paired!(live_and_exhausted);
paired!(persisted_result_identity);
paired!(iterator_protocol);
paired!(suffix_retry_same_group);
paired!(suffix_retry_published_prefix);
paired!(rolled_back_exhaustion);

#[test]
fn reject_wrong_mode_without_iterators() {
    let point = || Program::compile_mutable(&cursor_checks::scripts(), 7, SEED).unwrap();
    assert_ne!(catalog().profile(), point().profile());
    let wrong = |store, program| {
        assert!(matches!(
            DeliveryMachine::create_indexed(store, program, Limits::default(), b""),
            Err(super::Error::Rejected("wrong Map publication mode"))
        ));
    };
    wrong(MemoryStore::new_mutable_publication(), catalog());
    wrong(MemoryStore::new_cursor_publication(), point());
    let store = indexed(MemoryStore::new_cursor_publication(), |s| s)
        .machine
        .unwrap()
        .into_store();
    assert!(matches!(
        DeliveryMachine::resume_indexed(store, point(), Limits::default()),
        Err(super::Error::Rejected("wrong Map publication mode"))
    ));
}

#[cfg(feature = "publication-test-hooks")]
#[test]
fn lost_ack_keeps_cursor_and_batch() {
    use ironhorse_snapshot::{publication::Reconciliation, StoreError};
    use ironhorse_store_sqlite::set_publication_test_hook;
    let dir = tempfile::tempdir().unwrap();
    let mut h = sqlite(&dir.path().join("reconcile.db"));
    h.vm().deliver(1, "prefix_a", 100_000).unwrap();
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
        h.vm().deliver(2, "prefix_b", 100_000),
        Err(super::Error::Unresolved)
    ));
    assert_eq!(h.vm().reconcile(true).unwrap(), Reconciliation::Committed);
    assert_eq!(h.state().pending.len(), 1);
    h.vm().deliver(2, "prefix_b", 100_000).unwrap();
    h.publish(b"B");
    h.reopen();
    let state = h.state();
    assert_eq!(state.frontier, 2);
    assert_eq!(state.pending.len(), 2);
    assert_eq!(state.pending[0].2, [41, 1, 11]);
    assert_eq!(state.pending[1].2, [42, 2, 42, 1, 71]);
}

#[test]
fn recovery_projection_boundary() {
    let fresh = |limits| {
        DeliveryMachine::create_indexed(
            MemoryStore::new_cursor_publication(),
            catalog(),
            limits,
            b"",
        )
        .unwrap()
    };
    let mut probe = fresh(Limits::default());
    let receipt = probe.deliver(1, "prefix_a", 100_000).unwrap();
    let reserve = probe.usage().recovery_reserve;
    for work in [reserve - 1, reserve] {
        let mut m = fresh(Limits {
            max_recovery_work: work,
            ..Limits::default()
        });
        let result = m.deliver(1, "prefix_a", 100_000);
        if work < reserve {
            assert!(matches!(
                result,
                Err(super::Error::Capacity("extended recovery work"))
            ));
            assert_eq!(m.usage().inputs, 0);
        } else {
            assert_eq!(result.unwrap(), receipt);
            assert!(matches!(
                m.deliver(2, "prefix_b", 1),
                Err(super::Error::Fuel { .. })
            ));
            assert_eq!(m.usage().recovery_spent, reserve);
            assert_eq!(m.usage().replay_executions, 1);
            assert_eq!(m.usage().replay_raw, u128::from(receipt.raw));
        }
        assert_eq!(m.committed().unwrap().frontier, 0);
    }
}

fn resume(path: &Path) -> DeliveryMachine<SqliteHeapStore> {
    let program = catalog();
    let db = SqliteHeapStore::open_cursor_publication(path, program.profile()).unwrap();
    DeliveryMachine::resume_indexed(db, program, Limits::default()).unwrap()
}

#[test]
fn resumed_bound_above_u32_skips_prior_yield() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide.db");
    drop(sqlite(&path));
    // Advance the ordinal domain without materializing billions of deleted rows.
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "BEGIN;
        UPDATE mutable_map_row SET ordinal = ordinal + 4294967303;
        UPDATE mutable_map_header SET next_ordinal = next_ordinal + 4294967303;
        COMMIT;",
    )
    .unwrap();
    drop(db);
    let mut m = resume(&path);
    m.deliver(1, "identity_start", 100_000).unwrap();
    m.publish([1; 16], b"wide").unwrap();
    drop(m);
    let mut m = resume(&path);
    m.deliver(2, "identity_read", 100_000).unwrap();
    m.publish([2; 16], b"next").unwrap();
    let history = m.committed().unwrap();
    assert_eq!(history.pending[0].effects[0].bytes, [1, 11, 1]);
    assert_eq!(
        history.pending[1].effects[0].bytes,
        [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 11, 2, 22, 3, 33, 1]
    );
}

#[test]
fn selected_row_fault_is_not_exhaustion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("seek.db");
    let mut h = sqlite(&path);
    h.vm().deliver(1, "identity_start", 100_000).unwrap();
    h.publish(b"active");
    let before = h.vm().committed().unwrap();
    drop(h);
    let db = rusqlite::Connection::open(&path).unwrap();
    let slot: Vec<u8> = db
        .query_row(
            "SELECT key_slot FROM mutable_map_row WHERE ordinal=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        db.execute(
            "UPDATE mutable_map_row SET key_slot=zeroblob(20) WHERE ordinal=1",
            []
        )
        .unwrap(),
        1
    );
    drop(db);
    let mut m = resume(&path);
    let fault = m.deliver(2, "identity_read", 100_000);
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
    let db = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE mutable_map_row SET key_slot=? WHERE ordinal=1",
            [slot]
        )
        .unwrap(),
        1
    );
    drop(db);
    let mut m = resume(&path);
    m.deliver(2, "identity_read", 100_000).unwrap();
    m.publish([2; 16], b"restored").unwrap();
    let history = m.committed().unwrap();
    assert_eq!(
        history.pending[1].effects[0].bytes,
        [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 11, 2, 22, 3, 33, 1]
    );
}

// [[MapNextIndex]] survives ordinary changes to the iterator's prototype.
#[test]
fn brand_survives_a_guest_prototype_change() {
    let program = || {
        Program::compile_cursor(&[
        ("prepare", "globalThis.it=m.keys(); globalThis.next=it.next; Object.setPrototypeOf(it,null); emit(new Uint8Array([next.call(it).value]));"),
        ("check", "emit(new Uint8Array([Object.getPrototypeOf(it)===null, next.call(it).value]));")
    ],7,SEED).unwrap()
    };
    let mut m = DeliveryMachine::create_indexed(
        MemoryStore::new_cursor_publication(),
        program(),
        Limits::default(),
        b"",
    )
    .unwrap();
    m.deliver(1, "prepare", 100_000).unwrap();
    m.publish([1; 16], b"altered").unwrap();
    assert_eq!(m.committed().unwrap().pending[0].effects[0].bytes, [1]);
    let mut m =
        DeliveryMachine::resume_indexed(m.into_store(), program(), Limits::default()).unwrap();
    m.deliver(2, "check", 100_000).unwrap();
    m.publish([2; 16], b"checked").unwrap();
    assert_eq!(m.committed().unwrap().pending[1].effects[0].bytes, [1, 2]);
}

#[test]
fn helper_close_and_job_leave_the_underlying_cursor_live() {
    let program = || {
        Program::compile_cursor(&[
        ("begin", "globalThis.it=m.values(); globalThis.h=it.take(2); emit(new Uint8Array([h.next().value]));"),
        ("job", "Promise.resolve().then(()=>{m.set(2,45); emit(new Uint8Array([h.return().done,h.next().done,it.next().value]));});"),
        ("finish", "emit(new Uint8Array([h.next().done,it.next().value,it.next().done]));"),
    ],7,SEED).unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("helper.db");
    let profile = program().profile();
    let store = SqliteHeapStore::create_cursor_publication(&path, profile).unwrap();
    let m = DeliveryMachine::create_indexed(store, program(), Limits::default(), b"").unwrap();
    m.into_store().close().unwrap();
    for (i, (case, expected)) in [
        ("begin", &[11][..]),
        ("job", &[1, 1, 45][..]),
        ("finish", &[1, 33, 1][..]),
    ]
    .into_iter()
    .enumerate()
    {
        let store = SqliteHeapStore::open_cursor_publication(&path, profile).unwrap();
        let mut m = DeliveryMachine::resume_indexed(store, program(), Limits::default()).unwrap();
        m.deliver(i as u64 + 1, case, 100_000).unwrap();
        m.publish([i as u8 + 1; 16], case.as_bytes()).unwrap();
        assert_eq!(m.committed().unwrap().pending[i].effects[0].bytes, expected);
        m.into_store().close().unwrap();
    }
}

#[test]
fn dropping_private_prefix_leaves_the_original_head() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unpublished.db");
    let mut h = sqlite(&path);
    let seed = h.vm().committed().unwrap();
    let a = h.vm().deliver(1, "prefix_a", 100_000).unwrap();
    let b = h.vm().deliver(2, "prefix_b", 100_000).unwrap();
    h.abort();
    assert_eq!(h.vm().deliver(1, "prefix_a", 100_000).unwrap(), a);
    assert!(matches!(
        h.vm().deliver(2, "prefix_b", b.whole - 1),
        Err(super::Error::Fuel { .. })
    ));
    // The writer is exclusive. End its lease without publishing or explicitly aborting A.
    drop(h);
    let mut m = resume(&path);
    assert_eq!(m.committed().unwrap(), seed);
    assert_eq!(m.deliver(1, "prefix_a", 100_000).unwrap(), a);
    assert_eq!(m.deliver(2, "prefix_b", 100_000).unwrap(), b);
    m.publish([1; 16], b"funded").unwrap();
    let batch = m.committed().unwrap().pending.pop().unwrap();
    assert_eq!(batch.effects.len(), 2);
    assert_eq!(batch.effects[0].bytes, [41, 1, 11]);
    assert_eq!(batch.effects[1].bytes, [42, 2, 42, 1, 71]);
}
