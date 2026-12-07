use super::*;
use ironhorse_snapshot::{machine::resume_publication_from_store, Signature};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const PATH_VAR: &str = "IH_M3_TRANSACTION_DB";
const AFTER: &str = "IH_M3_TRANSACTION_AFTER";
const DISPOSE: &str = "IH_M3_TRANSACTION_DISPOSE";
const SPLIT_PATH: &str = "IH_M3_SPLIT_PUBLICATION_DB";

struct Writer(Child);
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn suspend(committed: bool) -> Result<(), ironhorse_snapshot::store::StoreError> {
    if committed == std::env::var_os(AFTER).is_some() {
        let path = std::env::var_os(PATH_VAR).unwrap();
        std::fs::write(Path::new(&path).with_extension("ready"), b"ready").unwrap();
        // Bound the lifetime even if the parent disappears.
        std::thread::sleep(Duration::from_secs(60));
        panic!("transaction child outlived the parent");
    }
    Ok(())
}

fn reopen(path: &Path) -> DeliveryMachine<SqliteHeapStore> {
    let program = program();
    let store = SqliteHeapStore::open_publication(path, program.profile()).unwrap();
    DeliveryMachine::resume(store, program, Limits::default()).unwrap()
}

fn stage(m: &mut DeliveryMachine<SqliteHeapStore>) {
    m.deliver(2, "a", FUEL).unwrap();
    m.deliver(3, "next", FUEL).unwrap();
}

fn raw_state(path: &Path) -> Vec<(String, Vec<u8>)> {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let mut stmt = db
        .prepare("SELECT key,value FROM meta ORDER BY key")
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

fn wait_for_writer(writer: &mut Writer, marker: &Path) {
    let start = Instant::now();
    while !marker.exists() {
        assert!(writer.0.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn exercise() {
    if let Some(path) = std::env::var_os(PATH_VAR) {
        let mut m = reopen(path.as_ref());
        let disposing = std::env::var_os(DISPOSE).is_some();
        if !disposing {
            stage(&mut m);
        }
        let batch = m.committed().unwrap().head;
        ironhorse_store_sqlite::set_publication_test_hook(suspend);
        if disposing {
            m.dispose(batch, b"sent").unwrap();
        } else {
            m.publish([2; 16], b"committed").unwrap();
        }
        panic!("missed transaction boundary");
    }
    for disposing in [false, true] {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("recovery.db");
            drop(seed(&path, Rc::new(Capture::default())));
            if disposing {
                let mut m = reopen(&path);
                stage(&mut m);
                m.publish([2; 16], b"committed").unwrap();
            }
            let before = reopen(&path).committed().unwrap();
            let original = raw_state(&path);
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact", "consumer_transaction_crash"])
                .stdout(std::process::Stdio::null())
                .env(PATH_VAR, &path)
                .env_remove(AFTER)
                .env_remove(DISPOSE);
            if after {
                cmd.env(AFTER, "1");
            }
            if disposing {
                cmd.env(DISPOSE, "1");
            }
            let mut writer = Writer(cmd.spawn().unwrap());
            wait_for_writer(&mut writer, &path.with_extension("ready"));
            let observed = raw_state(&path);
            assert_eq!(observed != original, after);
            writer.0.kill().unwrap();
            assert!(!writer.0.wait().unwrap().success());
            assert_eq!(raw_state(&path), observed);

            let mut m = reopen(&path);
            let state = m.committed().unwrap();
            if !after {
                assert_eq!(state, before);
                if disposing {
                    m.dispose(before.head, b"sent").unwrap();
                } else {
                    stage(&mut m);
                    m.publish([3; 16], b"committed").unwrap();
                }
            }
            let state = m.committed().unwrap();
            assert_eq!(state.frontier, 3);
            assert_eq!(
                state.last_proof.as_ref().unwrap().id,
                if after || disposing { [2; 16] } else { [3; 16] }
            );
            if disposing {
                assert_eq!(state.transaction, b"sent");
                assert!(state.pending.is_empty());
                assert!(state.last_disposition.is_some());
            } else {
                assert_eq!(state.transaction, b"committed");
                assert_eq!(state.pending.len(), 1);
                assert_eq!(
                    state.pending[0]
                        .effects
                        .iter()
                        .map(|e| (e.tag, e.bytes.clone()))
                        .collect::<Vec<_>>(),
                    [(7, vec![41]), (7, vec![42])]
                );
            }
            m.deliver(4, "next", FUEL).unwrap();
            m.publish([4; 16], b"resumed").unwrap();
            let resumed = m.committed().unwrap();
            assert_eq!(resumed.frontier, 4);
            assert_eq!(resumed.pending.len(), if disposing { 1 } else { 2 });
            assert_eq!(resumed.pending.last().unwrap().effects[0].bytes, [43]);
        }
    }
}

const SPLIT_ID: [u8; 16] = [2; 16];
const SPLIT_CURSOR: &[u8] = b"source/3";

fn split_writer(path: &Path) {
    let mut db = Connection::open(path).unwrap();
    db.execute_batch(
        "CREATE TABLE deferred_outbox (key TEXT PRIMARY KEY, value BLOB NOT NULL);
         CREATE TRIGGER defer_outbox AFTER INSERT ON meta
         WHEN NEW.key LIKE 'native-publication:fixture-v1:batch:%'
         BEGIN
           INSERT INTO deferred_outbox VALUES (NEW.key, NEW.value);
           DELETE FROM meta WHERE key = NEW.key;
         END;",
    )
    .unwrap();
    let catalog = program();
    let capture = Rc::new(Capture::default());
    let store = Treatment::open(path, catalog.profile(), capture.clone());
    let mut consumer = DeliveryMachine::resume(store, catalog, Limits::default()).unwrap();
    stage_ab(&mut consumer);
    // The trigger defers the batch, so a real consumer write commits the
    // heap and control but leaves the publication unresolved.
    assert!(matches!(
        consumer.publish(SPLIT_ID, SPLIT_CURSOR),
        Err(Error::Unresolved)
    ));
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM deferred_outbox", [], |row| row
            .get::<_, u64>(0))
            .unwrap(),
        1
    );
    let request = capture.publication.borrow();
    std::fs::write(
        path.with_extension("digest"),
        request.as_ref().unwrap().input_digest,
    )
    .unwrap();
    std::fs::write(path.with_extension("ready"), b"ready").unwrap();

    let start = Instant::now();
    while !path.with_extension("release").exists() {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(10));
    }
    let second = db.transaction().unwrap();
    second.execute_batch("DROP TRIGGER defer_outbox;").unwrap();
    assert_eq!(
        second
            .execute(
                "INSERT INTO meta SELECT key, value FROM deferred_outbox",
                []
            )
            .unwrap(),
        1
    );
    second.execute_batch("DROP TABLE deferred_outbox;").unwrap();
    second.commit().unwrap();
    assert_eq!(consumer.reconcile(true).unwrap(), Reconciliation::Committed);
    std::fs::write(path.with_extension("finished"), b"finished").unwrap();
}

// The observer does not use the publisher's session, request reconciliation,
// or cached guest state. The child is stopped at a durable boundary whenever
// it is still live during these reads.
fn independently_read_tuple(path: &Path, signature: &Signature) -> (PublicationSnapshot, String) {
    let profile = program().profile();
    let store = SqliteHeapStore::open_publication(path, profile).unwrap();
    let (mut session, snapshot) =
        resume_publication_from_store(&store, signature, profile).unwrap();
    let (code, names) = ironhorse_compile::compile_atoms("globalThis.n;").unwrap();
    let vm = session.machine_mut();
    let code = vm
        .relink_native_delivery(&code, &ironhorse_vm::parse_symbols(&names))
        .unwrap();
    let outcome = vm.run(&code);
    assert!(outcome.completed, "{outcome:?}");
    (snapshot, outcome.result)
}

fn transition_digest(submitted: &PublicationRequest) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"ironhorse-native-publication-fixture-v1");
    hash.update(submitted.profile);
    hash.update(submitted.expected.heap.0);
    hash.update(submitted.expected.revision.to_be_bytes());
    hash.update(submitted.id);
    hash.update(submitted.input_count.to_be_bytes());
    hash.update(submitted.input_digest);
    hash.update((submitted.effects.len() as u64).to_be_bytes());
    for effect in &submitted.effects {
        hash.update(effect.tag.to_be_bytes());
        hash.update((effect.bytes.len() as u64).to_be_bytes());
        hash.update(&effect.bytes);
    }
    hash.update((submitted.transaction.len() as u64).to_be_bytes());
    hash.update(&submitted.transaction);
    hash.finalize().into()
}

fn accepts_complete_tuple(
    observed: &(PublicationSnapshot, String),
    old: &PublicationSnapshot,
    submitted: &PublicationRequest,
) -> bool {
    let (snapshot, marker) = observed;
    if snapshot.head == old.head {
        return snapshot == old && marker == "7";
    }
    let Some(proof) = &snapshot.last_proof else {
        return false;
    };
    snapshot.head.revision == old.head.revision + 1
        && snapshot.head.heap != old.head.heap
        && snapshot.profile == old.profile
        && snapshot.frontier == old.frontier + 2
        && snapshot.transaction == SPLIT_CURSOR
        && snapshot.last_disposition == old.last_disposition
        && marker == "42"
        && proof.id == SPLIT_ID
        && proof.expected == old.head
        && proof.committed == snapshot.head
        && proof.transition_digest == transition_digest(submitted)
        && matches!(snapshot.pending.as_slice(), [batch]
            if &batch.proof == proof && batch.effects == submitted.effects)
}

pub(super) fn exercise_split_publication() {
    if let Some(path) = std::env::var_os(SPLIT_PATH) {
        return split_writer(path.as_ref());
    }
    for finish in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recovery.db");
        drop(seed(&path, Rc::new(Capture::default())));
        let store = SqliteHeapStore::open_publication(&path, program().profile()).unwrap();
        let signature = store.manifest().unwrap().signature;
        drop(store);
        let before = independently_read_tuple(&path, &signature);
        assert_eq!(before.0.frontier, 1);
        assert_eq!(before.0.transaction, b"source/1");
        assert!(before.0.pending.is_empty());

        let mut writer = Writer(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "consumer_split_publication_crash"])
                .stdout(std::process::Stdio::null())
                .env(SPLIT_PATH, &path)
                .spawn()
                .unwrap(),
        );
        wait_for_writer(&mut writer, &path.with_extension("ready"));
        let request = PublicationRequest {
            expected: before.0.head,
            profile: before.0.profile,
            id: SPLIT_ID,
            input_count: 2,
            input_digest: std::fs::read(path.with_extension("digest"))
                .unwrap()
                .try_into()
                .unwrap(),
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
            transaction: SPLIT_CURSOR.to_vec(),
        };
        assert!(
            accepts_complete_tuple(&before, &before.0, &request),
            "initial guest marker: {:?}",
            before.1
        );
        let gap = independently_read_tuple(&path, &signature);
        assert_eq!(gap.1, "42");
        assert_eq!(gap.0.frontier, 3);
        assert_eq!(gap.0.transaction, SPLIT_CURSOR);
        assert!(gap.0.pending.is_empty());
        assert!(!accepts_complete_tuple(&gap, &before.0, &request));

        if finish {
            std::fs::write(path.with_extension("release"), b"release").unwrap();
            wait_for_writer(&mut writer, &path.with_extension("finished"));
            assert!(writer.0.wait().unwrap().success());
            let recovered = independently_read_tuple(&path, &signature);
            assert_eq!(recovered.0.metadata, gap.0.metadata);
            assert!(accepts_complete_tuple(&recovered, &before.0, &request));
        } else {
            writer.0.kill().unwrap();
            assert!(!writer.0.wait().unwrap().success());
            let recovered = independently_read_tuple(&path, &signature);
            assert_eq!(recovered, gap);
            assert!(!accepts_complete_tuple(&recovered, &before.0, &request));
        }
    }
}
