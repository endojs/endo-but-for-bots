//! Real close/reopen on SQLite and the same guest program in the resident oracle.
use super::{
    indexed_checks, DeliveryMachine, Fixture, Harness, HeapStore, Limits, MemoryStore, Program,
    ResultOfInput, SqliteHeapStore, State,
};
use std::path::Path;

const SEED: &str = r#""use strict";
globalThis.m = new Map();
m.set(1099511627776, {marker: 305419896});
m.set(1099511627780, {marker: 123});"#;

fn catalog() -> Program {
    Program::compile_indexed(&indexed_checks::scripts(), 7, SEED).unwrap()
}

struct Indexed<S: HeapStore> {
    inner: Fixture<S>,
    reopen_store: Box<dyn Fn(S) -> S>,
    receipts: Vec<ResultOfInput>,
}

impl<S: HeapStore + 'static> Indexed<S> {
    fn create(store: S, reopen: impl Fn(S) -> S + 'static) -> Self {
        let vm = DeliveryMachine::create_indexed(store, catalog(), Limits::default(), b"").unwrap();
        Self {
            inner: Fixture {
                machine: Some(vm),
                next: 1,
            },
            reopen_store: Box::new(reopen),
            receipts: vec![],
        }
    }
}

impl<S: HeapStore + 'static> Harness for Indexed<S> {
    fn input(&mut self, ordinal: u64, name: &str, fuel: u64) -> ResultOfInput {
        let result = self.inner.input(ordinal, name, fuel);
        self.receipts.push(result.clone());
        result
    }
    fn publish(&mut self, transaction: &[u8]) {
        self.inner.publish(transaction);
    }
    fn abort(&mut self) {
        self.inner.abort();
    }
    fn reopen(&mut self) {
        let before = self.inner.vm().committed().unwrap();
        let store = self.inner.machine.take().unwrap().into_store();
        let reopened = (self.reopen_store)(store);
        let vm = DeliveryMachine::resume_indexed(reopened, catalog(), Limits::default()).unwrap();
        assert_eq!(vm.committed().unwrap(), before);
        self.inner.machine = Some(vm);
    }
    fn state(&mut self) -> State {
        self.inner.state()
    }
}

fn sqlite(path: &Path) -> Indexed<SqliteHeapStore> {
    let profile = catalog().profile();
    let db = SqliteHeapStore::create_indexed_publication(path, profile).unwrap();
    let path = path.to_owned();
    Indexed::create(db, move |store| {
        drop(store);
        SqliteHeapStore::open_indexed_publication(&path, profile).unwrap()
    })
}

macro_rules! paired {
    ($case:ident) => {
        #[test]
        fn $case() {
            let mut resident = Indexed::create(MemoryStore::new(), |s| s);
            indexed_checks::$case(&mut resident);
            let dir = tempfile::tempdir().unwrap();
            let mut indexed = sqlite(&dir.path().join("history.sqlite"));
            indexed_checks::$case(&mut indexed);
            assert!(!resident.receipts.is_empty());
            assert_eq!(resident.receipts, indexed.receipts);
        }
    };
}

paired!(map_pub_wake);
paired!(map_pub_emit);
paired!(map_pub_rollback);
paired!(map_pub_rollback_inspect);
paired!(map_pub_abort);
paired!(map_pub_backlog);

#[test]
fn initializer_and_indexed_domain_are_bound_before_reopen() {
    let ordinary = Program::compile(&indexed_checks::scripts(), 7).unwrap();
    let other =
        Program::compile_indexed(&indexed_checks::scripts(), 7, "globalThis.m = new Map();")
            .unwrap();
    assert_ne!(ordinary.profile(), catalog().profile());
    assert_ne!(other.profile(), catalog().profile());
    assert!(
        DeliveryMachine::create(MemoryStore::new(), catalog(), Limits::default(), b"").is_err()
    );
    assert!(
        DeliveryMachine::create_indexed(MemoryStore::new(), ordinary, Limits::default(), b"")
            .is_err()
    );
    let dir = tempfile::tempdir().unwrap();
    // A matching digest on the legacy publication adapter cannot opt it
    // into a profile that requires indexed rows on disk.
    let legacy_path = dir.path().join("legacy.sqlite");
    let legacy = SqliteHeapStore::open_publication(&legacy_path, catalog().profile()).unwrap();
    assert!(DeliveryMachine::create_indexed(legacy, catalog(), Limits::default(), b"").is_err());
    let legacy = SqliteHeapStore::open_publication(&legacy_path, catalog().profile()).unwrap();
    assert!(legacy.manifest().is_err());
    drop(legacy);
    let path = dir.path().join("history.sqlite");
    let mut fixture = sqlite(&path);
    let before = fixture.state();
    drop(fixture);
    let db = SqliteHeapStore::open_indexed_publication(&path, catalog().profile()).unwrap();
    assert!(DeliveryMachine::resume_indexed(db, other, Limits::default()).is_err());
    let db = SqliteHeapStore::open_indexed_publication(&path, catalog().profile()).unwrap();
    let vm = DeliveryMachine::resume_indexed(db, catalog(), Limits::default()).unwrap();
    assert_eq!(vm.committed().unwrap().frontier, before.frontier);
}

#[test]
fn private_initializer_cannot_throw_or_emit() {
    for seed in [
        "throw 7;",
        "emit(new Uint8Array([7]));",
        "Promise.resolve().then(()=>emit(new Uint8Array([7])));",
    ] {
        let program = Program::compile_indexed(&indexed_checks::scripts(), 7, seed).unwrap();
        assert!(DeliveryMachine::create_indexed(
            MemoryStore::new(),
            program,
            Limits::default(),
            b""
        )
        .is_err());
    }
}

fn resume(path: &Path) -> DeliveryMachine<SqliteHeapStore> {
    let program = catalog();
    let db = SqliteHeapStore::open_indexed_publication(path, program.profile()).unwrap();
    DeliveryMachine::resume_indexed(db, program, Limits::default()).unwrap()
}

#[test]
fn point_publication_leaves_index_rows_clean() {
    for (name, expected) in [
        ("map_pub_hit", &[0x78, 0x56, 0x34, 0x12][..]),
        ("map_pub_miss", &[0][..]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("point.sqlite");
        drop(sqlite(&path));
        let mut vm = resume(&path);
        vm.deliver(1, name, 1_000_000).unwrap();
        assert_eq!(vm.committed().unwrap().frontier, 0);
        vm.publish([1; 16], b"marker").unwrap();
        let store = vm.into_store();
        let counts = store.trial_read_counts();
        assert_eq!(counts.key_reads, 1, "{counts:?}");
        assert_eq!(counts.rows, u64::from(name == "map_pub_hit"), "{counts:?}");
        assert_eq!(counts.order_reads, 0);
        assert_eq!(counts.header_update_attempts, 0);
        assert_eq!(counts.entry_update_attempts, 0);
        assert_eq!(counts.owner_retire_attempts, 0);
        assert_eq!(counts.full_scan_steps, 0);
        drop(store);
        let committed = resume(&path).committed().unwrap();
        assert_eq!(committed.frontier, 1);
        assert_eq!(committed.pending.len(), 1);
        let batch = &committed.pending[0];
        assert_eq!(batch.effects.len(), 1);
        assert_eq!(batch.effects[0].tag, 7);
        assert_eq!(batch.effects[0].bytes, expected);
        assert_eq!(Some(batch.proof), committed.last_proof);
    }
}

#[test]
fn exit_around_publish_preserves_map_and_occurrence() {
    const CHILD: &str = "IH_M4P_RECOVERY_PATH";
    const AFTER: &str = "IH_M4P_EXIT_AFTER_COMMIT";
    if let Some(path) = std::env::var_os(CHILD) {
        let mut vm = resume(path.as_ref());
        vm.deliver(1, "map_pub_a", 1_000_000).unwrap();
        if std::env::var_os(AFTER).is_some() {
            vm.publish([3; 16], b"edit").unwrap();
        }
        // Skip Drop. This is a process interruption on either side of
        // publish. Faults between SQL statements need independent controls.
        std::process::exit(73);
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite");
    drop(sqlite(&path));
    let original = resume(&path).committed().unwrap();
    for after in [false, true] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "indexed::exit_around_publish_preserves_map_and_occurrence",
            ])
            .env(CHILD, &path)
            .env_remove(AFTER);
        if after {
            child.env(AFTER, "1");
        }
        let output = child.output().unwrap();
        assert_eq!(output.status.code(), Some(73), "{output:?}");
        let mut vm = resume(&path);
        let state = vm.committed().unwrap();
        if !after {
            assert_eq!(state, original);
            continue;
        }
        assert_eq!(state.frontier, 1);
        assert_eq!(state.transaction, b"edit");
        let proof = state.last_proof.unwrap();
        assert_eq!(proof.id, [3; 16]);
        assert_eq!(proof.expected, original.head);
        assert_eq!(state.pending.len(), 1);
        assert_eq!(proof, state.pending[0].proof);
        assert_eq!(state.pending[0].effects[0].bytes, [41]);
        vm.deliver(2, "map_pub_inspect", 1_000_000).unwrap();
        vm.publish([4; 16], b"observe").unwrap();
        drop(vm);
        let mut vm = resume(&path);
        let pending = vm.committed().unwrap().pending;
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0], state.pending[0]);
        assert_eq!(pending[1].effects[0].bytes, [41, 123, 0]);
        vm.dispose(proof.committed, b"ack").unwrap();
        drop(vm);
        let final_state = resume(&path).committed().unwrap();
        assert_eq!(final_state.frontier, 2);
        assert_eq!(final_state.pending, pending[1..]);
    }
}

#[test]
fn transaction_limit_refuses_before_publication_or_disposition() {
    use ironhorse_snapshot::store::INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES as MAX;
    let bytes = vec![5; MAX + 1];
    let dir = tempfile::tempdir().unwrap();
    let mut fixture = sqlite(&dir.path().join("cursor.sqlite"));
    let vm = fixture.inner.vm();
    vm.deliver(1, "map_pub_hit", 1_000_000).unwrap();
    assert!(matches!(
        vm.publish([1; 16], &bytes),
        Err(super::Error::Capacity(_))
    ));
    assert_eq!(vm.committed_metadata().unwrap().frontier, 0);
    assert_eq!(vm.usage().inputs, 1);
    vm.publish([1; 16], &bytes[..MAX]).unwrap();
    fixture.reopen();
    let vm = fixture.inner.vm();
    let before = vm.committed().unwrap();
    assert_eq!(before.transaction, bytes[..MAX]);
    assert!(matches!(
        vm.dispose(before.head, &bytes),
        Err(super::Error::Capacity(_))
    ));
    assert_eq!(vm.committed().unwrap(), before);
    vm.dispose(before.head, &bytes[..MAX]).unwrap();
    fixture.reopen();
    assert!(fixture.state().pending.is_empty());
}
