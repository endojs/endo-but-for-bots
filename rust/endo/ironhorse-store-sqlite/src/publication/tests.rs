use super::*;
use ironhorse_snapshot::machine::{
    begin_publication_store_session, checkpoint_publication_to_store, resume_publication_from_store,
};
use ironhorse_snapshot::publication::{PublicationRequest, Reconciliation};
use ironhorse_snapshot::store::HeapStore;
use ironhorse_snapshot::Signature;
use ironhorse_vm::{Interp, RunOutcome};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[path = "../../tests/common/mod.rs"]
mod common;

const PROFILE: PublicationProfile = [71; 32];
const CHILD_DB: &str = "ENDO_M3_SQLITE_TEST_CHILD_DB";
const CHILD_PHASE: &str = "ENDO_M3_SQLITE_TEST_CHILD_PHASE";

fn signature() -> Signature {
    Signature::new("ironhorse-native-publication-control")
}

fn run(interp: &mut Interp, source: &str) -> RunOutcome {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    interp.link_intrinsics(&ironhorse_vm::parse_symbols(&names));
    let outcome = interp.run(&code);
    assert!(outcome.completed, "{outcome:?}");
    outcome
}

fn seed(path: &Path) -> PublicationHead {
    let mut store = SqliteHeapStore::open_publication(path, PROFILE).unwrap();
    let mut machine = Interp::new();
    assert_eq!(run(&mut machine, "var n = 7; n;").result, "7");
    begin_publication_store_session(machine, &signature(), &mut store, PROFILE, b"cursor:0")
        .map_err(|(_, error)| error)
        .unwrap();
    let seed = store.read_publication(PROFILE).unwrap();
    assert_eq!(seed.frontier, 0);
    assert_eq!(seed.transaction, b"cursor:0");
    assert!(seed.pending.is_empty());
    store.close().unwrap();
    seed.head
}

fn request(expected: PublicationHead) -> PublicationRequest {
    PublicationRequest {
        expected,
        profile: PROFILE,
        id: [3; 16],
        input_count: 2,
        input_digest: [4; 32],
        effects: vec![
            Effect {
                tag: 7,
                bytes: vec![41],
            },
            Effect {
                tag: 7,
                bytes: vec![42],
            },
        ],
        transaction: b"cursor:2".to_vec(),
    }
}

fn check_scalar(path: &Path, expected: &str) {
    let store = SqliteHeapStore::open_publication(path, PROFILE).unwrap();
    let (mut session, snapshot) =
        resume_publication_from_store(&store, &signature(), PROFILE).unwrap();
    assert_eq!(session.cranks(), snapshot.frontier);
    assert_eq!(run(session.machine_mut(), "n;").result, expected);
}

fn independently_read(reader: &Connection) -> (PublicationSnapshot, Vec<Vec<u8>>) {
    let tx = reader.unchecked_transaction().unwrap();
    let tuple = read_snapshot(&tx, PROFILE).unwrap();
    let pages = tx
        .prepare("SELECT bytes FROM slot_pages ORDER BY page")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    tx.commit().unwrap();
    (tuple, pages)
}

fn check_committed(snapshot: &PublicationSnapshot, submitted: &PublicationRequest) {
    assert_eq!(snapshot.frontier, 2);
    assert_eq!(snapshot.transaction, b"cursor:2");
    assert_eq!(
        snapshot.reconcile(submitted, true),
        Reconciliation::Committed
    );
    assert_eq!(snapshot.pending.len(), 1);
    let pending = &snapshot.pending[0];
    assert_eq!(pending.effects, submitted.effects);
    assert_eq!(pending.proof.id, submitted.id);
    assert_ne!(pending.occurrence_id(0), pending.occurrence_id(1));
}

struct LiveChild(Child);

impl Drop for LiveChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn subprocess_fault(committed: bool) -> Result<(), StoreError> {
    let phase = std::env::var(CHILD_PHASE).unwrap();
    if committed == (phase == "after") {
        let path = PathBuf::from(std::env::var_os(CHILD_DB).unwrap());
        std::fs::write(path.with_extension("reached"), phase).unwrap();
        loop {
            std::thread::park();
        }
    }
    Ok(())
}

#[test]
fn publication_writer_child() {
    let Some(path) = std::env::var_os(CHILD_DB) else {
        return;
    };
    let mut store = SqliteHeapStore::open_publication(PathBuf::from(path), PROFILE).unwrap();
    let (mut session, seed) = resume_publication_from_store(&store, &signature(), PROFILE).unwrap();
    assert_eq!(run(session.machine_mut(), "n = 42; n;").result, "42");
    session.set_cranks(2);
    FAULT.set(Some(subprocess_fault));
    checkpoint_publication_to_store(&mut session, &signature(), &mut store, &request(seed.head))
        .unwrap();
    panic!("writer returned without reaching the crash boundary");
}

#[test]
fn publication_crash_before_and_after_commit() {
    for phase in ["before", "after"] {
        let dir = common::TempDir::new(&format!("native-publication-{phase}"));
        let path = dir.join("heap.sqlite");
        let expected = seed(&path);
        let submitted = request(expected);
        let reader =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let original = independently_read(&reader);
        let mut child = LiveChild(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "publication::tests::publication_writer_child"])
                .env(CHILD_DB, &path)
                .env(CHILD_PHASE, phase)
                .stdout(Stdio::null())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap(),
        );
        let start = Instant::now();
        while !path.with_extension("reached").exists() {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "writer exited before {phase}"
            );
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "writer never reached {phase}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let live = independently_read(&reader);
        if phase == "before" {
            assert_eq!(live, original);
            assert_eq!(
                live.0.reconcile(&submitted, false),
                Reconciliation::Unresolved
            );
        } else {
            check_committed(&live.0, &submitted);
            assert_ne!(live.1, original.1);
        }
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        drop(reader);
        let reader =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let recovered = independently_read(&reader);
        assert_eq!(recovered, live);
        if phase == "before" {
            assert_eq!(
                recovered.0.reconcile(&submitted, true),
                Reconciliation::Absent
            );
            check_scalar(&path, "7");
        } else {
            check_committed(&recovered.0, &submitted);
            check_scalar(&path, "42");

            // Deliberately tear the fixture using a raw connection. The
            // independent oracle must reject its missing output batch.
            drop(reader);
            let breaker = Connection::open(&path).unwrap();
            delete_batch(&breaker, recovered.0.head).unwrap();
            let torn = independently_read(&breaker);
            assert_eq!(torn.1, recovered.1);
            assert_eq!(torn.0.head, recovered.0.head);
            assert_eq!(torn.0.frontier, recovered.0.frontier);
            assert_eq!(torn.0.transaction, recovered.0.transaction);
            assert_ne!(torn.0.pending, recovered.0.pending);
        }
    }
}

fn fail_before(committed: bool) -> Result<(), StoreError> {
    if committed {
        Ok(())
    } else {
        Err(StoreError::Io("fixture failed before commit".into()))
    }
}

fn fail_after(committed: bool) -> Result<(), StoreError> {
    if committed {
        Err(StoreError::Io("fixture lost commit acknowledgement".into()))
    } else {
        Ok(())
    }
}

#[test]
fn publication_faults_and_disposition() {
    let dir = common::TempDir::new("native-publication-faults");
    let path = dir.join("heap.sqlite");
    let expected = seed(&path);
    assert!(SqliteHeapStore::open(&path).is_err());
    assert!(SqliteHeapStore::open_publication(&path, [72; 32]).is_err());
    let mut store = SqliteHeapStore::open_publication(&path, PROFILE).unwrap();
    let (mut attempted, seed) =
        resume_publication_from_store(&store, &signature(), PROFILE).unwrap();
    let mut submitted = request(expected);
    assert_eq!(run(attempted.machine_mut(), "n = 42; n;").result, "42");
    let mismatch =
        checkpoint_publication_to_store(&mut attempted, &signature(), &mut store, &submitted);
    assert!(matches!(mismatch, Err(StoreError::BatchRejected(_))));
    assert_eq!(store.read_publication(PROFILE).unwrap(), seed);
    attempted.set_cranks(2);
    FAULT.set(Some(fail_before));
    let failure =
        checkpoint_publication_to_store(&mut attempted, &signature(), &mut store, &submitted);
    FAULT.set(None);
    assert!(matches!(failure, Err(StoreError::Io(_))));
    assert_eq!(store.read_publication(PROFILE).unwrap(), seed);
    drop(attempted);

    let (mut retry, _) = resume_publication_from_store(&store, &signature(), PROFILE).unwrap();
    assert_eq!(run(retry.machine_mut(), "n = 42; n;").result, "42");
    submitted.id = [5; 16];
    retry.set_cranks(2);
    FAULT.set(Some(fail_after));
    let failure = checkpoint_publication_to_store(&mut retry, &signature(), &mut store, &submitted);
    FAULT.set(None);
    assert!(matches!(failure, Err(StoreError::PublicationUncertain(_))));
    drop(retry);

    let (mut session, first) =
        resume_publication_from_store(&store, &signature(), PROFILE).unwrap();
    check_committed(&first, &submitted);
    assert_eq!(run(session.machine_mut(), "n += 1; n;").result, "43");
    let second_request = PublicationRequest {
        expected: first.head,
        profile: PROFILE,
        id: [6; 16],
        input_count: 1,
        input_digest: [7; 32],
        effects: vec![Effect {
            tag: 7,
            bytes: vec![43],
        }],
        transaction: b"cursor:3".to_vec(),
    };
    session.set_cranks(3);
    checkpoint_publication_to_store(&mut session, &signature(), &mut store, &second_request)
        .unwrap();
    let second = store.read_publication(PROFILE).unwrap();
    assert_eq!(second.pending.len(), 2);
    assert_eq!(second.pending[0], first.pending[0]);
    assert!(store
        .dispose_publication(PROFILE, first.head, first.head, b"stale")
        .is_err());

    let transaction = b"disposed:first;cursor:3";
    FAULT.set(Some(fail_before));
    let failure = store.dispose_publication(PROFILE, second.head, first.head, transaction);
    FAULT.set(None);
    assert!(matches!(failure, Err(StoreError::Io(_))));
    assert_eq!(store.read_publication(PROFILE).unwrap(), second);

    FAULT.set(Some(fail_after));
    let failure = store.dispose_publication(PROFILE, second.head, first.head, transaction);
    FAULT.set(None);
    assert!(matches!(failure, Err(StoreError::PublicationUncertain(_))));
    drop(store);

    let reader = Connection::open(&path).unwrap();
    let disposed = independently_read(&reader).0;
    assert_eq!(
        disposed.reconcile_disposition(second.head, first.head, transaction, true),
        Reconciliation::Committed
    );
    assert_eq!(disposed.frontier, second.frontier);
    assert_eq!(disposed.head.heap, second.head.heap);
    assert_eq!(&disposed.pending, &second.pending[1..]);
    assert_eq!(disposed.transaction, transaction);
    assert_eq!(
        disposed.reconcile(&second_request, true),
        Reconciliation::Committed
    );
    check_scalar(&path, "43");

    // Substituting an otherwise valid manifest with a different crank
    // count must make both metadata discovery and trial reopen fail closed.
    let mut manifest = SqliteHeapStore::stored_manifest(&reader).unwrap().unwrap();
    manifest.cranks += 1;
    reader
        .execute(
            "UPDATE meta SET value = ?1 WHERE key = ?2",
            params![manifest.encode(), crate::META_MANIFEST],
        )
        .unwrap();
    let corrupt_frontier = StoreError::Snapshot(SnapshotError::Corrupt(
        "native publication frontier differs from heap crank count",
    ));
    assert_eq!(
        read_snapshot(&reader, PROFILE).unwrap_err(),
        corrupt_frontier
    );
    assert_eq!(
        SqliteHeapStore::open_publication(&path, PROFILE).unwrap_err(),
        corrupt_frontier,
    );
}
