#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::{
    Effect, PendingBatch, PublicationCommit, PublicationHead, PublicationMetadata,
    PublicationProfile, PublicationRequest, PublicationSnapshot, Reconciliation,
};
use ironhorse_snapshot::store::{CommitVerifier, HeapStore, StoreError, StoreManifest};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryControl;
use rusqlite::{Connection, OpenFlags};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Instant;

const FUEL: u64 = 1_000_000_000;

fn program() -> Program {
    Program::compile(
        &[
            ("seed", "globalThis.n = 7;"),
            ("a", "globalThis.n = 41; emit(new Uint8Array([n]));"),
            ("silent", "globalThis.n++; new Uint8Array([n]);"),
            ("next", "globalThis.n++; emit(new Uint8Array([n]));"),
        ],
        7,
    )
    .unwrap()
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Reply {
    #[default]
    Normal,
    Uncertain,
    Exit,
}

#[derive(Clone, Copy, Default)]
enum MetadataRead {
    #[default]
    Normal,
    FailReplay {
        fail_restore: bool,
    },
    Unavailable,
}

#[derive(Default)]
struct Capture {
    forged: RefCell<Option<PendingBatch>>,
    reply: Cell<Reply>,
    unavailable: Cell<bool>,
    metadata_read: Cell<MetadataRead>,
    publication: RefCell<Option<PublicationRequest>>,
}

struct Treatment {
    store: SqliteHeapStore,
    capture: Rc<Capture>,
}

impl Treatment {
    fn open(db: &Path, profile: PublicationProfile, capture: Rc<Capture>) -> Self {
        Self {
            store: SqliteHeapStore::open_publication(db, profile).unwrap(),
            capture,
        }
    }

    fn return_reply(&self, result: Result<(), StoreError>) -> Result<(), StoreError> {
        result?;
        match self.capture.reply.get() {
            Reply::Normal => Ok(()),
            Reply::Uncertain => Err(StoreError::PublicationUncertain("suppressed reply".into())),
            Reply::Exit => std::process::exit(76),
        }
    }
}

impl HeapStore for Treatment {
    fn is_publication_store(&self) -> Result<bool, StoreError> {
        self.store.is_publication_store()
    }
    fn manifest(&self) -> Result<StoreManifest, StoreError> {
        self.store.manifest()
    }
    fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
        self.store.read_small_state()
    }
    fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
        self.store.read_slot_page(page)
    }
    fn read_chunk_extent(&self, extent: u32) -> Result<Vec<u8>, StoreError> {
        self.store.read_chunk_extent(extent)
    }
    fn read_free_seg(&self, segment: u32) -> Result<Vec<u8>, StoreError> {
        self.store.read_free_seg(segment)
    }
    fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
        self.store.inventory()
    }
    fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
        self.store.page_edges()
    }
    fn read_publication_metadata(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationMetadata, StoreError> {
        match self.capture.metadata_read.get() {
            MetadataRead::Normal => self.store.read_publication_metadata(profile),
            MetadataRead::FailReplay { fail_restore } => {
                self.capture.metadata_read.set(if fail_restore {
                    MetadataRead::Unavailable
                } else {
                    MetadataRead::Normal
                });
                Err(StoreError::Io("fixture replay metadata unavailable".into()))
            }
            MetadataRead::Unavailable => Err(StoreError::Io(
                "fixture restore metadata unavailable".into(),
            )),
        }
    }
    fn read_publication(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationSnapshot, StoreError> {
        if self.capture.unavailable.get() {
            return Err(StoreError::Io("fixture reader unavailable".into()));
        }
        let mut snapshot = self.store.read_publication(profile)?;
        if let Some(batch) = self.capture.forged.borrow().as_ref() {
            snapshot.pending.push(batch.clone());
        }
        Ok(snapshot)
    }
    fn commit_verified(&mut self, verify: &mut CommitVerifier<'_>) -> Result<(), StoreError> {
        self.store.commit_verified(verify)
    }
    fn commit_publication_verified(
        &mut self,
        publication: &PublicationCommit<'_>,
        verify: &mut CommitVerifier<'_>,
    ) -> Result<(), StoreError> {
        if let PublicationCommit::Publish(request) = publication {
            self.capture.publication.replace(Some((*request).clone()));
            if self.capture.reply.get() == Reply::Exit {
                use std::io::Write;
                let path = std::env::var_os("IH_ATOMIC_REQUEST").unwrap();
                let mut file = std::fs::File::create(path).unwrap();
                file.write_all(&request.input_digest).unwrap();
                file.sync_all().unwrap();
            }
        }
        let result = self.store.commit_publication_verified(publication, verify);
        self.return_reply(result)
    }
    fn dispose_publication(
        &mut self,
        profile: PublicationProfile,
        expected: PublicationHead,
        batch: PublicationHead,
        data: &[u8],
    ) -> Result<(), StoreError> {
        let result = self
            .store
            .dispose_publication(profile, expected, batch, data);
        self.return_reply(result)
    }
}

fn seed(path: &Path, capture: Rc<Capture>) -> DeliveryMachine<Treatment> {
    let program = program();
    let store = Treatment::open(path, program.profile(), capture);
    let mut machine =
        DeliveryMachine::create(store, program, Limits::default(), b"initial").unwrap();
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"source/1").unwrap();
    machine
}

fn stage_ab(machine: &mut DeliveryMachine<Treatment>) {
    machine.deliver(2, "a", FUEL).unwrap();
    machine.deliver(3, "next", FUEL).unwrap();
}

fn observe(path: &Path) -> PublicationSnapshot {
    let program = program();
    let store = SqliteHeapStore::open_publication(path, program.profile()).unwrap();
    store.read_publication(program.profile()).unwrap()
}

fn pending_rows(path: &Path) -> Vec<(String, Vec<u8>)> {
    let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut statement = reader
        .prepare(
            "SELECT key, value FROM meta
         WHERE key LIKE 'native-publication:fixture-v1:%'
         ORDER BY key",
        )
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn recovery_read_failure_preserves_both_causes() {
    for fail_restore in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("machine.db");
        let capture = Rc::new(Capture::default());
        let mut machine = seed(&path, capture.clone());
        let committed = machine.committed().unwrap();
        machine.deliver(2, "a", FUEL).unwrap();
        let reserve = machine.usage().recovery_reserve;

        capture
            .metadata_read
            .set(MetadataRead::FailReplay { fail_restore });
        let error = machine.deliver(3, "next", 0).unwrap_err();
        let cause = if fail_restore {
            let Error::Recovery { cause, restore } = error else {
                panic!("expected both recovery errors, got {error:?}");
            };
            assert!(matches!(
                *restore,
                Error::Store(StoreError::Io(message)) if message == "fixture restore metadata unavailable"
            ));
            *cause
        } else {
            error
        };
        assert!(matches!(
            cause,
            Error::Store(StoreError::Io(message)) if message == "fixture replay metadata unavailable"
        ));
        let failed = machine.last_failed_recovery().unwrap();
        assert_eq!(failed.recovery_attempts, 1);
        assert_eq!(failed.recovery_spent, reserve);
        assert_eq!(failed.replay_executions, 0);
        assert_eq!(machine.usage().inputs, 0);

        if fail_restore {
            assert_eq!(observe(&path), committed);
            assert!(matches!(
                machine.committed(),
                Err(Error::Engine("resume required"))
            ));
            capture.metadata_read.set(MetadataRead::Normal);
            assert!(matches!(
                machine.deliver(2, "next", FUEL),
                Err(Error::Engine("resume required"))
            ));
            assert!(matches!(
                machine.publish([2; 16], b"source/2"),
                Err(Error::Engine("resume required"))
            ));
            machine = DeliveryMachine::resume(machine.into_store(), program(), Limits::default())
                .unwrap();
        }
        assert_eq!(machine.committed().unwrap(), committed);
        assert_eq!(machine.usage().recovery_spent, 0);
        assert_eq!(machine.usage().recovery_attempts, 0);
        assert!(matches!(
            machine.publish([2; 16], b"empty"),
            Err(Error::Rejected("empty group"))
        ));

        machine.deliver(2, "next", FUEL).unwrap();
        machine.publish([3; 16], b"source/2").unwrap();
        let next = machine.committed().unwrap();
        assert_eq!(next.frontier, 2);
        assert_eq!(next.transaction, b"source/2");
        assert_eq!(next.pending.len(), 1);
        assert_eq!(
            next.pending[0].effects,
            [Effect {
                tag: 7,
                bytes: vec![8],
            }]
        );
    }
}

fn seed_with_output(path: &Path, capture: Rc<Capture>) -> DeliveryMachine<Treatment> {
    let mut machine = seed(path, capture);
    machine.deliver(2, "a", FUEL).unwrap();
    machine.publish([2; 16], b"source/2").unwrap();
    machine
}

fn reset_cause(error: Error, fail_restore: bool) -> Error {
    if !fail_restore {
        return error;
    }
    let Error::Recovery { cause, restore } = error else {
        panic!("expected both recovery errors, got {error:?}");
    };
    assert!(matches!(
        *restore,
        Error::Store(StoreError::Io(message)) if message == "fixture restore metadata unavailable"
    ));
    *cause
}

fn check_reset(
    mut machine: DeliveryMachine<Treatment>,
    path: &Path,
    committed: &PublicationSnapshot,
    fail_restore: bool,
) {
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.usage().recovery_attempts, 0);
    assert_eq!(machine.usage().recovery_spent, 0);
    assert_eq!(machine.usage().replay_executions, 0);
    assert!(machine.last_failed_recovery().is_none());
    assert_eq!(observe(path), *committed);
    if fail_restore {
        assert!(matches!(
            machine.committed(),
            Err(Error::Engine("resume required"))
        ));
        assert!(matches!(
            machine.deliver(3, "next", FUEL),
            Err(Error::Engine("resume required"))
        ));
        assert!(matches!(
            machine.publish([3; 16], b"unattached"),
            Err(Error::Engine("resume required"))
        ));
        drop(machine);
        let program = program();
        let store = Treatment::open(path, program.profile(), Rc::new(Capture::default()));
        machine = DeliveryMachine::resume(store, program, Limits::default()).unwrap();
    }

    let restored = machine.committed().unwrap();
    assert_eq!(restored, *committed);
    let retained = &committed.pending[0];
    let occurrence = retained.occurrence_id(0).unwrap();
    assert_eq!(restored.pending[0].occurrence_id(0), Some(occurrence));
    assert!(matches!(
        machine.publish([3; 16], b"empty"),
        Err(Error::Rejected("empty group"))
    ));
    machine.deliver(3, "next", FUEL).unwrap();
    machine.publish([4; 16], b"source/3").unwrap();
    let next = machine.committed().unwrap();
    assert_eq!(next.frontier, 3);
    assert_eq!(next.pending.len(), 2);
    assert_eq!(&next.pending[0], retained);
    assert_eq!(next.pending[0].occurrence_id(0), Some(occurrence));
    assert_eq!(
        next.pending[1].effects,
        [Effect {
            tag: 7,
            bytes: vec![42]
        }]
    );
}

#[test]
fn interruption_and_restore_failures() {
    for cancel in [true, false] {
        for fail_restore in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("machine.db");
            let capture = Rc::new(Capture::default());
            let mut machine = seed_with_output(&path, capture.clone());
            let committed = machine.committed().unwrap();
            machine.deliver(3, "next", FUEL).unwrap();
            let control = if cancel {
                DeliveryControl {
                    cancellation: Some(Arc::new(AtomicBool::new(true))),
                    ..DeliveryControl::default()
                }
            } else {
                DeliveryControl {
                    deadline: Some(Instant::now()),
                    ..DeliveryControl::default()
                }
            };
            if fail_restore {
                capture.metadata_read.set(MetadataRead::Unavailable);
            }
            let error = machine
                .deliver_controlled(4, "next", FUEL, control)
                .unwrap_err();
            let cause = reset_cause(error, fail_restore);
            assert!(
                matches!(
                    (cancel, &cause),
                    (true, Error::Cancelled) | (false, Error::TimedOut)
                ),
                "unexpected interruption cause: {cause:?}"
            );
            check_reset(machine, &path, &committed, fail_restore);
        }
    }
}

#[test]
fn write_and_restore_failures() {
    for disposing in [false, true] {
        for fail_restore in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("machine.db");
            let capture = Rc::new(Capture::default());
            let mut machine = seed_with_output(&path, capture.clone());
            let committed = machine.committed().unwrap();
            let old_rows = pending_rows(&path);
            let (pending_at_failure, message) = if disposing {
                (0, "fixture failure after batch removal")
            } else {
                machine.deliver(3, "next", FUEL).unwrap();
                (2, "fixture failure after batch write")
            };
            let injector = Connection::open(&path).unwrap();
            injector
                .execute_batch(&format!(
                    "CREATE TRIGGER fixture_fail_write BEFORE UPDATE ON meta
         WHEN OLD.key = 'native-publication:fixture-v1:state'
         BEGIN
           SELECT CASE WHEN (
             SELECT COUNT(*) FROM meta WHERE key LIKE 'native-publication:fixture-v1:batch:%'
           ) = {pending_at_failure} THEN RAISE(ABORT, '{message}')
             ELSE RAISE(ABORT, 'fixture failed before modifying batches') END;
         END;"
                ))
                .unwrap();
            if fail_restore {
                capture.metadata_read.set(MetadataRead::Unavailable);
            }
            let error = if disposing {
                machine.dispose(committed.pending[0].proof.committed, b"source/2+ack/2")
            } else {
                machine.publish([3; 16], b"source/3")
            }
            .unwrap_err();
            let cause = reset_cause(error, fail_restore);
            let Error::Store(error) = cause else {
                panic!("unexpected write cause: {cause:?}");
            };
            assert!(error.to_string().contains(message), "{error}");
            assert_eq!(pending_rows(&path), old_rows);
            injector
                .execute_batch("DROP TRIGGER fixture_fail_write;")
                .unwrap();
            drop(injector);
            check_reset(machine, &path, &committed, fail_restore);
        }
    }
}

#[test]
fn sqlite_late_failure_then_lost_publication_and_disposition_replies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("machine.db");
    let capture = Rc::new(Capture::default());
    let mut machine = seed(&path, capture.clone());
    let seed = observe(&path);
    let old_rows = pending_rows(&path);
    stage_ab(&mut machine);

    let injector = Connection::open(&path).unwrap();
    injector
        .execute_batch(
            "CREATE TRIGGER fixture_fail_late BEFORE UPDATE ON meta
         WHEN OLD.key = 'native-publication:fixture-v1:state'
         BEGIN
           SELECT CASE WHEN EXISTS (
             SELECT 1 FROM meta WHERE key LIKE 'native-publication:fixture-v1:batch:%'
           ) THEN RAISE(ABORT, 'fixture failure after batch write')
             ELSE RAISE(ABORT, 'fixture failed before batch write') END;
         END;",
        )
        .unwrap();
    let result = machine.publish([2; 16], b"source/3");
    let Err(Error::Store(error)) = result else {
        panic!("unexpected result: {result:?}")
    };
    assert!(
        error
            .to_string()
            .contains("fixture failure after batch write"),
        "{error}"
    );
    assert_eq!(observe(&path), seed);
    assert_eq!(pending_rows(&path), old_rows);
    let rejected = capture.publication.borrow().clone().unwrap();
    assert_eq!(seed.reconcile(&rejected, true), Reconciliation::Absent);
    injector
        .execute_batch("DROP TRIGGER fixture_fail_late;")
        .unwrap();
    drop(injector);

    stage_ab(&mut machine);
    capture.reply.set(Reply::Uncertain);
    assert!(matches!(
        machine.publish([3; 16], b"source/3"),
        Err(Error::Unresolved)
    ));
    assert!(matches!(machine.committed(), Err(Error::Unresolved)));
    let committed = observe(&path);
    assert_eq!(committed.frontier, 3);
    assert_eq!(committed.transaction, b"source/3");
    let request = capture.publication.borrow().clone().unwrap();
    assert_eq!(
        committed.reconcile(&request, true),
        Reconciliation::Committed
    );
    let mut wrong = request;
    wrong.transaction.push(0);
    assert_eq!(
        committed.reconcile(&wrong, true),
        Reconciliation::Unresolved
    );
    assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Committed);
    let first = committed.pending[0].clone();
    assert_eq!(
        first
            .effects
            .iter()
            .map(|effect| (effect.tag, effect.bytes[0]))
            .collect::<Vec<_>>(),
        [(7, 41), (7, 42)]
    );

    capture.reply.set(Reply::Normal);
    machine.deliver(4, "next", FUEL).unwrap();
    machine.publish([4; 16], b"source/4").unwrap();
    let old = observe(&path);
    assert_eq!(old.pending[0], first);
    assert_eq!(old.pending[1].effects[0].bytes, [43]);

    let before_dispose = pending_rows(&path);
    let injector = Connection::open(&path).unwrap();
    injector
        .execute_batch(
            "CREATE TRIGGER fixture_fail_disposition BEFORE UPDATE ON meta
         WHEN OLD.key = 'native-publication:fixture-v1:state'
         BEGIN
           SELECT CASE WHEN (
             SELECT COUNT(*) FROM meta WHERE key LIKE 'native-publication:fixture-v1:batch:%'
           ) = 1 THEN RAISE(ABORT, 'fixture failure after batch removal')
             ELSE RAISE(ABORT, 'fixture failed before batch removal') END;
         END;",
        )
        .unwrap();
    let result = machine.dispose(first.proof.committed, b"source/4+ack/3");
    let Err(Error::Store(error)) = result else {
        panic!("unexpected result: {result:?}")
    };
    assert!(
        error
            .to_string()
            .contains("fixture failure after batch removal"),
        "{error}"
    );
    assert_eq!(observe(&path), old);
    assert_eq!(pending_rows(&path), before_dispose);
    injector
        .execute_batch("DROP TRIGGER fixture_fail_disposition;")
        .unwrap();
    drop(injector);

    capture.reply.set(Reply::Uncertain);
    assert!(matches!(
        machine.dispose(first.proof.committed, b"source/4+ack/3"),
        Err(Error::Unresolved)
    ));
    assert!(matches!(machine.committed(), Err(Error::Unresolved)));
    let retired = observe(&path);
    assert_eq!(retired.pending, old.pending[1..]);
    assert_eq!(retired.frontier, old.frontier);
    assert_eq!(retired.head.heap, old.head.heap);
    assert_eq!(retired.transaction, b"source/4+ack/3");
    assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Committed);
    assert_eq!(machine.committed().unwrap(), retired);
}

#[test]
fn process_exits_after_sqlite_commit_before_delivery_adapter_reply() {
    if let Some(path) = std::env::var_os("IH_ATOMIC_CHILD") {
        let capture = Rc::new(Capture::default());
        let program = program();
        let store = Treatment::open(Path::new(&path), program.profile(), capture.clone());
        let mut machine = DeliveryMachine::resume(store, program, Limits::default()).unwrap();
        stage_ab(&mut machine);
        capture.reply.set(Reply::Exit);
        machine.publish([2; 16], b"source/3").unwrap();
        panic!("store wrapper did not exit before returning the receipt");
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("machine.db");
    let request_path = dir.path().join("input-digest");
    drop(seed(&path, Rc::new(Capture::default())));
    let seed = observe(&path);
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "process_exits_after_sqlite_commit_before_delivery_adapter_reply",
        ])
        .env("IH_ATOMIC_CHILD", &path)
        .env("IH_ATOMIC_REQUEST", &request_path)
        .output()
        .unwrap();
    assert_eq!(
        child.status.code(),
        Some(76),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );

    let saved = observe(&path);
    assert_eq!(saved.frontier, 3);
    assert_eq!(saved.transaction, b"source/3");
    let request = PublicationRequest {
        expected: seed.head,
        profile: program().profile(),
        id: [2; 16],
        input_count: 2,
        input_digest: std::fs::read(request_path).unwrap().try_into().unwrap(),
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
        transaction: b"source/3".to_vec(),
    };
    assert_eq!(saved.reconcile(&request, true), Reconciliation::Committed);
    assert_eq!(saved.pending.len(), 1);
    assert_eq!(saved.pending[0].effects, request.effects);
    let occurrence = saved.pending[0].occurrence_id(0).unwrap();
    assert_ne!(occurrence, saved.pending[0].occurrence_id(1).unwrap());

    let program = program();
    let store = SqliteHeapStore::open_publication(&path, program.profile()).unwrap();
    let mut machine = DeliveryMachine::resume(store, program, Limits::default()).unwrap();
    assert_eq!(machine.committed().unwrap(), saved);
    machine.deliver(4, "next", FUEL).unwrap();
    machine.publish([3; 16], b"source/4").unwrap();
    let next = observe(&path);
    assert_eq!(next.pending[0].occurrence_id(0), Some(occurrence));
    assert_eq!(next.pending[1].effects[0].bytes, [43]);
    assert_eq!(next.reconcile(&request, true), Reconciliation::Committed);
    let mut torn = next;
    torn.pending[0].effects[0].bytes[0] ^= 1;
    assert_eq!(torn.reconcile(&request, true), Reconciliation::Unresolved);
}

#[test]
fn reject_commit_proof_with_missing_batch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("machine.db");
    let capture = Rc::new(Capture::default());
    let mut machine = seed(&path, capture.clone());
    let injector = Connection::open(&path).unwrap();
    injector
        .execute_batch(
            "CREATE TRIGGER fixture_tear AFTER UPDATE ON meta
         WHEN OLD.key = 'native-publication:fixture-v1:state'
         BEGIN
           DELETE FROM meta WHERE key LIKE 'native-publication:fixture-v1:batch:%';
         END;",
        )
        .unwrap();
    stage_ab(&mut machine);
    capture.reply.set(Reply::Uncertain);
    assert!(matches!(
        machine.publish([2; 16], b"source/3"),
        Err(Error::Unresolved)
    ));
    let mixed = observe(&path);
    assert_eq!(mixed.frontier, 3);
    assert_eq!(mixed.transaction, b"source/3");
    assert!(mixed.pending.is_empty());
    let request = capture.publication.borrow().clone().unwrap();
    assert_eq!(mixed.reconcile(&request, true), Reconciliation::Unresolved);
    assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Unresolved);
}

#[path = "ironhorse_delivery/array_attributes.rs"]
mod array_attributes;
#[path = "ironhorse_delivery/array_sources.rs"]
mod array_sources;
#[path = "ironhorse_delivery/async_prices.rs"]
mod async_prices;
#[path = "ironhorse_delivery/combined_discovery.rs"]
mod combined_discovery;
#[path = "ironhorse_delivery/matched_emit.rs"]
mod matched_emit;
#[path = "ironhorse_delivery/reaction_work.rs"]
mod reaction_work;
#[path = "ironhorse_delivery/relink_admission.rs"]
mod relink_admission;
#[path = "ironhorse_delivery/sort_s1.rs"]
mod sort_s1;
#[path = "ironhorse_delivery/typed_sort.rs"]
mod typed_sort;

#[cfg(feature = "publication-test-hooks")]
#[path = "ironhorse_delivery/boundary.rs"]
mod boundary;

#[cfg(feature = "publication-test-hooks")]
#[test]
fn consumer_transaction_crash() {
    boundary::exercise()
}

#[cfg(feature = "publication-test-hooks")]
#[test]
fn consumer_split_publication_crash() {
    boundary::exercise_split_publication()
}

#[test]
fn unexpected_batch_at_the_selected_revision_keeps_attempt_unresolved() {
    for disposing in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("machine.db");
        let capture = Rc::new(Capture::default());
        let mut machine = seed(&path, capture.clone());
        let mut selected = if disposing {
            stage_ab(&mut machine);
            machine.publish([2; 16], b"source/3").unwrap();
            let batch = observe(&path).pending.pop().unwrap();
            capture.reply.set(Reply::Uncertain);
            assert!(matches!(
                machine.dispose(batch.proof.committed, b"sent"),
                Err(Error::Unresolved)
            ));
            assert!(observe(&path).pending.is_empty());
            batch
        } else {
            machine.deliver(2, "seed", FUEL).unwrap();
            capture.reply.set(Reply::Uncertain);
            assert!(matches!(
                machine.publish([2; 16], b"source/2"),
                Err(Error::Unresolved)
            ));
            let durable = observe(&path);
            assert!(durable.pending.is_empty());
            PendingBatch {
                proof: durable.last_proof.unwrap(),
                effects: vec![Effect {
                    tag: 7,
                    bytes: vec![41],
                }],
            }
        };
        selected.proof.committed.heap.0[0] ^= 1;
        capture.forged.replace(Some(selected));

        assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Unresolved);
        assert!(matches!(machine.committed(), Err(Error::Unresolved)));
    }
}

#[test]
fn sqlite_silent_publication_reconciles_without_retiring_an_older_batch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("machine.db");
    let capture = Rc::new(Capture::default());
    let mut machine = seed(&path, capture.clone());
    stage_ab(&mut machine);
    machine.publish([2; 16], b"source/3").unwrap();
    let before = observe(&path);
    let first = &before.pending[0];
    assert_eq!(before.pending.len(), 1);

    let catalog = program();
    let mut stale = DeliveryMachine::resume(
        Treatment::open(&path, catalog.profile(), Rc::new(Capture::default())),
        catalog,
        Limits::default(),
    )
    .unwrap();

    machine.deliver(4, "silent", FUEL).unwrap();
    capture.reply.set(Reply::Uncertain);
    assert!(matches!(
        machine.publish([3; 16], b"source/4"),
        Err(Error::Unresolved)
    ));

    let request = capture.publication.borrow().clone().unwrap();
    assert_eq!(request.expected, before.head);
    assert_eq!(request.input_count, 1);
    assert!(request.effects.is_empty());
    let committed = observe(&path);
    assert_eq!(committed.frontier, 4);
    assert_eq!(committed.transaction, b"source/4");
    assert_eq!(committed.head.revision, before.head.revision + 1);
    assert_ne!(committed.head.heap, before.head.heap);
    let proof = committed.last_proof.unwrap();
    assert_eq!(proof.id, [3; 16]);
    assert_eq!(proof.expected, before.head);
    assert_eq!(proof.committed, committed.head);
    assert_eq!(committed.pending, before.pending);
    assert_eq!(
        committed.reconcile(&request, true),
        Reconciliation::Committed
    );
    let committed_rows = pending_rows(&path);

    capture.unavailable.set(true);
    assert!(matches!(
        machine.reconcile(true),
        Err(Error::Store(StoreError::Io(message))) if message == "fixture reader unavailable"
    ));
    assert!(matches!(machine.committed(), Err(Error::Unresolved)));
    assert!(matches!(
        machine.deliver(5, "next", FUEL),
        Err(Error::Unresolved)
    ));
    assert!(matches!(
        machine.publish([4; 16], b"source/5"),
        Err(Error::Unresolved)
    ));
    assert!(matches!(
        machine.dispose(first.proof.committed, b"sent"),
        Err(Error::Unresolved)
    ));
    assert_eq!(pending_rows(&path), committed_rows);

    capture.unavailable.set(false);
    capture.reply.set(Reply::Normal);
    assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Committed);
    assert_eq!(machine.committed().unwrap(), committed);
    drop(machine);

    let catalog = program();
    let mut machine = DeliveryMachine::resume(
        Treatment::open(&path, catalog.profile(), capture),
        catalog,
        Limits::default(),
    )
    .unwrap();
    assert!(matches!(
        machine.deliver(4, "silent", FUEL),
        Err(Error::Rejected(_))
    ));
    machine.deliver(5, "next", FUEL).unwrap();
    machine.publish([4; 16], b"source/5").unwrap();
    let later = observe(&path);
    assert_eq!(later.frontier, 5);
    assert_eq!(later.transaction, b"source/5");
    assert_eq!(later.pending.len(), 2);
    assert_eq!(&later.pending[0], first);
    let second = &later.pending[1];
    assert_eq!(second.proof.id, [4; 16]);
    assert_eq!(second.proof.expected, committed.head);
    assert_eq!(second.proof.committed, later.head);
    assert_eq!(
        second.effects,
        [Effect {
            tag: 7,
            bytes: vec![44]
        }]
    );
    assert_ne!(second.occurrence_id(0), first.occurrence_id(0));

    let later_rows = pending_rows(&path);
    assert!(matches!(
        stale.dispose(first.proof.committed, b"stale acknowledgement"),
        Err(Error::Store(StoreError::BaselineMismatch { expected, found }))
            if expected == format!("{:?}", before.head) && found == format!("{:?}", later.head)
    ));
    assert_eq!(observe(&path), later);
    assert_eq!(pending_rows(&path), later_rows);

    machine
        .dispose(first.proof.committed, b"source/5+ack/3")
        .unwrap();
    let retired = observe(&path);
    assert_eq!(retired.frontier, later.frontier);
    assert_eq!(retired.head.heap, later.head.heap);
    assert_eq!(retired.head.revision, later.head.revision + 1);
    assert_eq!(retired.transaction, b"source/5+ack/3");
    assert_eq!(retired.pending, later.pending[1..]);
    assert_eq!(retired.pending[0].occurrence_id(0), second.occurrence_id(0));
}
