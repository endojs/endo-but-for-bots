//! Explicit successor admission and an indexed heap/outbox checkpoint.
#![forbid(unsafe_code)]

mod common;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{
    begin_publication_store_session, begin_store_session, checkpoint_publication_to_store,
    checkpoint_to_store, resume_indexed_publication_at, StoreSession,
};
use ironhorse_snapshot::publication::{
    Effect, PublicationHead, PublicationRequest, Reconciliation,
};
use ironhorse_snapshot::store::STORE_SCHEMA_VERSION;
use ironhorse_snapshot::{
    store_to_image, HeapStore, Signature, StoreError, StoreManifest, Version,
};
use ironhorse_store_sqlite::{indexed_publication_signature, SqliteHeapStore};
use ironhorse_vm::{parse_symbols, Interp};

const PROFILE: [u8; 32] = [0xa4; 32];

fn seed_vm(source: &str) -> Interp {
    let (code, names) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    let mut vm = Interp::new();
    vm.set_slot_ceiling(16_000_000).unwrap();
    vm.set_chunk_ceiling(512 * 1024 * 1024).unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    vm
}

fn seed(path: &Path) -> PublicationHead {
    seed_with(
        path,
        "lockdown(); var m = new Map(); m.set(1, 41); m.set(2, 42);",
    )
}

fn seed_with(path: &Path, source: &str) -> PublicationHead {
    let vm = seed_vm(source);
    let mut store = SqliteHeapStore::create_indexed_publication(path, PROFILE).unwrap();
    assert!(store.is_publication_store().unwrap());
    assert!(store.supports_slot_records());
    let signature = indexed_publication_signature(PROFILE);
    begin_publication_store_session(vm, &signature, &mut store, PROFILE, b"seed")
        .map_err(|(_, error)| error)
        .unwrap();
    let metadata = store.read_publication_metadata(PROFILE).unwrap();
    assert_eq!(metadata.frontier, 0);
    assert_eq!(metadata.transaction, b"seed");
    store.close().unwrap();
    metadata.head
}

#[test]
fn only_explicit_creation_initializes_a_fresh_private_file() {
    let dir = common::TempDir::new("indexed-publication-create");
    let path = dir.join("indexed");
    assert!(SqliteHeapStore::open_indexed_publication(&path, PROFILE).is_err());
    assert!(!path.exists());

    let mut uninitialized = SqliteHeapStore::create_indexed_publication(&path, PROFILE).unwrap();
    assert!(matches!(uninitialized.manifest(), Err(StoreError::Empty)));
    let vm = seed_vm("lockdown();");
    let result = begin_publication_store_session(
        vm,
        &indexed_publication_signature(PROFILE),
        &mut uninitialized,
        PROFILE,
        b"no-map",
    );
    assert!(matches!(result, Err((_, StoreError::Unsupported(_)))));
    uninitialized.close().unwrap();
    assert!(SqliteHeapStore::open_indexed_publication(&path, PROFILE).is_err());
    let clean = rusqlite::Connection::open(&path).unwrap();
    let app_id: i32 = clean
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .unwrap();
    let schema_count: usize = clean
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .unwrap();
    assert_eq!((app_id, schema_count), (0, 0));
}

#[test]
fn older_indexed_envelope_is_refused_without_a_restamp() {
    let dir = common::TempDir::new("indexed-publication-old-envelope");
    let path = dir.join("indexed");
    seed(&path);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let bytes: Vec<u8> = conn
        .query_row("SELECT value FROM meta WHERE key = 'manifest'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let mut manifest = StoreManifest::decode(&bytes).unwrap();
    assert_eq!(manifest.version, Version::current());
    assert_eq!(manifest.store_schema, STORE_SCHEMA_VERSION);
    manifest.store_schema = 38;
    manifest.version.format_version = 26;
    conn.execute(
        "UPDATE meta SET value = ?1 WHERE key = 'manifest'",
        [manifest.encode()],
    )
    .unwrap();
    conn.close().unwrap();

    let before = std::fs::read(&path).unwrap();
    assert!(matches!(
        SqliteHeapStore::open_indexed_publication(&path, PROFILE),
        Err(StoreError::Unsupported(
            "unexpected indexed publication envelope"
        ))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn historical_converter_refuses_a_fresh_ordinary_store_without_writing() {
    let dir = common::TempDir::new("current-store-trial-conversion");
    let path = dir.join("ordinary");
    let signature = Signature::new("current-ordinary-map");
    let mut store = SqliteHeapStore::open(&path).unwrap();
    let vm = seed_vm("globalThis.m = new Map([[1, 41]]);");
    begin_store_session(vm, &signature, &mut store)
        .map_err(|(_, error)| error)
        .unwrap();
    let current = store.manifest().unwrap();
    assert_eq!(current.store_schema, STORE_SCHEMA_VERSION);
    assert_eq!(current.version, Version::current());
    store.close().unwrap();
    let before = std::fs::read(&path).unwrap();

    let mut store = SqliteHeapStore::open(&path).unwrap();
    assert!(matches!(
        store.convert_trial_maps(&signature),
        Err(StoreError::Unsupported(
            "conversion requires an ordinary v38 fixture"
        ))
    ));
    assert_eq!(store.manifest().unwrap(), current);
    store.close().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn incompatible_modes_and_damaged_index_admission_leave_clean_files_unchanged() {
    let dir = common::TempDir::new("indexed-publication-admission");
    let path = dir.join("indexed");
    seed(&path);
    let before = std::fs::read(&path).unwrap();
    assert!(SqliteHeapStore::create_indexed_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open(&path).is_err());
    assert!(SqliteHeapStore::open_publication(&path, PROFILE).is_err());
    assert!(SqliteHeapStore::open_trial_maps(&path).is_err());
    assert!(SqliteHeapStore::open_indexed_publication(&path, [0; 32]).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);

    for damage in [
        "DROP INDEX indexed_publication_by_marker",
        "DROP INDEX trial_map_by_key",
        "DROP INDEX indexed_publication_by_marker;
         CREATE UNIQUE INDEX indexed_publication_by_marker ON meta (value)
         WHERE key >= 'native-publication:fixture-v1:batch:'
           AND key < 'native-publication:fixture-v1:batch;'",
        "DROP INDEX trial_map_by_key;
         CREATE UNIQUE INDEX trial_map_by_key ON trial_map_row (owner, ordinal)",
        "DROP INDEX trial_free_by_segment;
         CREATE INDEX trial_free_by_segment ON trial_free_slot (slot)",
        "DELETE FROM meta WHERE key = 'native-publication:indexed-v1:generation'",
        "PRAGMA journal_mode=DELETE",
    ] {
        let copy = dir.join("damaged");
        std::fs::copy(&path, &copy).unwrap();
        let conn = rusqlite::Connection::open(&copy).unwrap();
        conn.execute_batch(damage).unwrap();
        conn.close().unwrap();
        let before = std::fs::read(&copy).unwrap();
        assert!(
            SqliteHeapStore::open_indexed_publication(&copy, PROFILE).is_err(),
            "{damage}"
        );
        assert_eq!(std::fs::read(&copy).unwrap(), before);
    }

    let ordinary = dir.join("ordinary");
    SqliteHeapStore::open(&ordinary).unwrap().close().unwrap();
    assert!(SqliteHeapStore::open_indexed_publication(&ordinary, PROFILE).is_err());
    let m3 = dir.join("m3");
    SqliteHeapStore::open_publication(&m3, PROFILE)
        .unwrap()
        .close()
        .unwrap();
    assert!(SqliteHeapStore::open_indexed_publication(&m3, PROFILE).is_err());
}

type Backing = Rc<RefCell<SqliteHeapStore>>;

fn attach(path: &Path) -> (Backing, StoreSession) {
    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_indexed_publication(path, PROFILE).unwrap(),
    ));
    let metadata = store.borrow().read_publication_metadata(PROFILE).unwrap();
    let session = resume_indexed_publication_at(
        store.clone(),
        &indexed_publication_signature(PROFILE),
        &metadata,
    )
    .unwrap();
    (store, session)
}

fn run(session: &mut StoreSession, source: &str, expected: &str) {
    let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    let vm = session.machine_mut();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let result = vm.run(&code);
    assert!(result.completed, "{:?}", result.halt);
    assert_eq!(result.result, expected);
}

fn close(store: Backing, session: StoreSession) {
    drop(session);
    Rc::try_unwrap(store).unwrap().into_inner().close().unwrap();
}

#[test]
fn exclusive_owner_publishes_map_and_outbox_then_reopens_the_same_tuple() {
    let dir = common::TempDir::new("indexed-publication-pair");
    let path = dir.join("indexed");
    let head = seed(&path);
    let signature = indexed_publication_signature(PROFILE);
    let (store, mut session) = attach(&path);
    assert!(SqliteHeapStore::open_indexed_publication(&path, PROFILE).is_err());
    #[cfg(unix)]
    {
        let alias = dir.join("indexed-alias");
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        assert!(SqliteHeapStore::open_indexed_publication(&alias, PROFILE).is_err());
    }
    assert!(store_to_image(&*store.borrow()).is_err());
    run(&mut session, "var m; m.set(1, 99); m.get(1);", "99");
    session.set_cranks(1);
    assert!(checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut()).is_err());

    let request = PublicationRequest {
        expected: head,
        profile: PROFILE,
        id: [7; 16],
        input_count: 1,
        input_digest: [15; 32],
        effects: vec![Effect {
            tag: 7,
            bytes: vec![99],
        }],
        transaction: b"one".to_vec(),
    };
    let mut stale = request.clone();
    stale.expected.revision += 1;
    assert!(checkpoint_publication_to_store(
        &mut session,
        &signature,
        &mut *store.borrow_mut(),
        &stale,
    )
    .is_err());
    assert_eq!(
        store
            .borrow()
            .read_publication_metadata(PROFILE)
            .unwrap()
            .head,
        head
    );
    assert!(store
        .borrow()
        .read_publication(PROFILE)
        .unwrap()
        .pending
        .is_empty());
    checkpoint_publication_to_store(&mut session, &signature, &mut *store.borrow_mut(), &request)
        .unwrap();
    close(store, session);

    let (store, mut session) = attach(&path);
    run(&mut session, "var m; m.get(1) + m.get(2);", "141");
    let snapshot = store.borrow().read_publication(PROFILE).unwrap();
    assert_eq!(snapshot.frontier, 1);
    assert_eq!(
        snapshot.reconcile(&request, true),
        Reconciliation::Committed
    );
    assert_eq!(snapshot.pending.len(), 1);
    let batch = store
        .borrow()
        .read_indexed_publication_batch(PROFILE, snapshot.head)
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.pending[0], batch);
    assert_eq!(batch.occurrence_id(0), Some((snapshot.head.heap, 0)));
    session.set_cranks(2);
    let mut next = PublicationRequest {
        expected: snapshot.head,
        input_digest: [23; 32],
        effects: vec![Effect {
            tag: 7,
            bytes: vec![42],
        }],
        ..request
    };
    assert!(checkpoint_publication_to_store(
        &mut session,
        &signature,
        &mut *store.borrow_mut(),
        &next,
    )
    .is_err());
    next.id = [8; 16];
    checkpoint_publication_to_store(&mut session, &signature, &mut *store.borrow_mut(), &next)
        .unwrap();
    let latest_head = store
        .borrow()
        .read_publication_metadata(PROFILE)
        .unwrap()
        .head;
    session.set_cranks(3);
    let older_marker = PublicationRequest {
        expected: latest_head,
        id: [7; 16],
        ..next
    };
    assert!(checkpoint_publication_to_store(
        &mut session,
        &signature,
        &mut *store.borrow_mut(),
        &older_marker,
    )
    .is_err());
    assert_eq!(
        store
            .borrow()
            .read_publication_metadata(PROFILE)
            .unwrap()
            .head,
        latest_head
    );
    let counts = store.borrow().trial_read_counts();
    assert_eq!(counts.key_reads, 2);
    assert_eq!(counts.entry_update_attempts, 0);
    assert_eq!(counts.header_update_attempts, 0);
    assert_eq!(counts.owner_retire_attempts, 0);
    close(store, session);

    let mut store = SqliteHeapStore::open_indexed_publication(&path, PROFILE).unwrap();
    let snapshot = store.read_publication(PROFILE).unwrap();
    assert_eq!(snapshot.frontier, 2);
    assert_eq!(snapshot.pending.len(), 2);
    assert_eq!(snapshot.pending[0], batch);
    let latest = store
        .read_indexed_publication_batch(PROFILE, snapshot.head)
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.pending[1], latest);
    store
        .dispose_publication(PROFILE, snapshot.head, batch.proof.committed, b"ack")
        .unwrap();
    store.close().unwrap();

    let store = SqliteHeapStore::open_indexed_publication(&path, PROFILE).unwrap();
    assert!(store
        .read_indexed_publication_batch(PROFILE, batch.proof.committed)
        .unwrap()
        .is_none());
    assert_eq!(
        store.read_publication(PROFILE).unwrap().pending,
        vec![latest]
    );
    store.close().unwrap();

    // The newest disposition proof binds the control transaction even
    // when its predecessor's output is no longer pending.
    let conn = rusqlite::Connection::open(&path).unwrap();
    const STATE: &str = "native-publication:fixture-v1:state";
    let mut state: Vec<u8> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [STATE], |row| {
            row.get(0)
        })
        .unwrap();
    *state.last_mut().unwrap() ^= 1;
    conn.execute(
        "UPDATE meta SET value = ?2 WHERE key = ?1",
        rusqlite::params![STATE, state],
    )
    .unwrap();
    conn.close().unwrap();
    assert!(SqliteHeapStore::open_indexed_publication(&path, PROFILE).is_err());
}

#[cfg(feature = "publication-test-hooks")]
mod sparse_slot_pages {
    use super::*;
    use ironhorse_snapshot::store::{derive_page_edges, slot_page_count, MemoryStore};
    use ironhorse_snapshot::{decode_slots, SLOTS_PER_PAGE, SLOT_RECORD_BYTES};
    use ironhorse_store_sqlite::set_publication_test_hook;

    const SEED: &str =
        "lockdown(); var m = new Map(); m.set(1, 41); var old = {tag: 1}; var keep = null;";
    const UPDATE: &str = "
        var old, keep, m;
        old.tag = 99;
        for (let i = 0; i < 320; ++i) keep = {prev: keep, mark: i};
        old.tag + m.get(1);
    ";

    fn fault_before(committed: bool) -> Result<(), StoreError> {
        if !committed {
            return Err(StoreError::Io("sparse patch rollback".into()));
        }
        Ok(())
    }

    fn fault_after(committed: bool) -> Result<(), StoreError> {
        if committed {
            return Err(StoreError::Io("sparse patch reply lost".into()));
        }
        Ok(())
    }

    fn canonical_heap(path: &Path) -> (StoreManifest, Vec<Vec<u8>>) {
        let store = SqliteHeapStore::open_indexed_publication(path, PROFILE).unwrap();
        let manifest = store.manifest().unwrap();
        let pages: Vec<_> = (0..slot_page_count(manifest.slot_count))
            .map(|page| store.read_slot_page(page).unwrap())
            .collect();
        let edges = store.page_edges().unwrap();
        for (page, bytes) in pages.iter().enumerate() {
            let page = page as u32;
            let records = decode_slots(bytes).unwrap();
            let targets = derive_page_edges(page, &records);
            assert_eq!(targets, edges[page as usize]);
            let (stored_targets, projections) =
                store.indexed_slot_projections(page, records.len()).unwrap();
            assert_eq!(targets, stored_targets);
            for (offset, bytes) in bytes.chunks_exact(SLOT_RECORD_BYTES).enumerate() {
                let index = page * SLOTS_PER_PAGE + offset as u32;
                assert_eq!(store.read_slot_record(index).unwrap(), bytes);
                assert_eq!(
                    derive_page_edges(page, &records[offset..offset + 1]),
                    projections[offset]
                );
            }
        }
        store.close().unwrap();
        (manifest, pages)
    }

    #[test]
    fn non_array_publication_patches_old_pages_and_appends_new_pages_atomically() {
        let dir = common::TempDir::new("indexed-sparse-slot-pages");
        let path = dir.join("indexed");
        let head = seed_with(&path, SEED);
        let (before, original) = canonical_heap(&path);
        assert_ne!(
            before.slot_count % SLOTS_PER_PAGE,
            0,
            "test needs a partial tail"
        );
        let signature = indexed_publication_signature(PROFILE);

        let mut full_pages = MemoryStore::new();
        let mut reference = begin_publication_store_session(
            seed_vm(SEED),
            &signature,
            &mut full_pages,
            PROFILE,
            b"seed",
        )
        .map_err(|(_, error)| error)
        .unwrap();
        assert!(!full_pages.supports_slot_records());
        assert_eq!(full_pages.manifest().unwrap().slot_count, before.slot_count);
        for (page, expected) in original.iter().enumerate() {
            assert_eq!(full_pages.read_slot_page(page as u32).unwrap(), *expected);
        }
        let reference_head = full_pages.read_publication_metadata(PROFILE).unwrap().head;
        run(&mut reference, UPDATE, "140");
        reference.set_cranks(1);
        checkpoint_publication_to_store(
            &mut reference,
            &signature,
            &mut full_pages,
            &PublicationRequest {
                expected: reference_head,
                profile: PROFILE,
                id: [2; 16],
                input_count: 1,
                input_digest: [15; 32],
                effects: vec![Effect {
                    tag: 7,
                    bytes: vec![140],
                }],
                transaction: b"sparse growth".to_vec(),
            },
        )
        .unwrap();
        let reference_count = full_pages.manifest().unwrap().slot_count;

        for (attempt, fault, result) in [
            (
                1,
                fault_before as fn(bool) -> Result<(), StoreError>,
                Reconciliation::Absent,
            ),
            (
                2,
                fault_after as fn(bool) -> Result<(), StoreError>,
                Reconciliation::Committed,
            ),
        ] {
            let (store, mut session) = attach(&path);
            assert!(!store.borrow().supports_array_publication());
            run(&mut session, UPDATE, "140");
            session.set_cranks(1);
            let request = PublicationRequest {
                expected: head,
                profile: PROFILE,
                id: [attempt; 16],
                input_count: 1,
                input_digest: [15; 32],
                effects: vec![Effect {
                    tag: 7,
                    bytes: vec![140],
                }],
                transaction: b"sparse growth".to_vec(),
            };
            let before_write = store.borrow().trial_read_counts();
            set_publication_test_hook(fault);
            let reply = checkpoint_publication_to_store(
                &mut session,
                &signature,
                &mut *store.borrow_mut(),
                &request,
            );
            set_publication_test_hook(|_| Ok(()));
            assert!(
                matches!(
                    (result, &reply),
                    (Reconciliation::Absent, Err(StoreError::Io(_)))
                        | (
                            Reconciliation::Committed,
                            Err(StoreError::PublicationUncertain(_))
                        )
                ),
                "{reply:?}"
            );
            let after_write = store.borrow().trial_read_counts();
            assert_eq!(after_write.slot_pages, before_write.slot_pages);
            let canonical_checks = after_write.slot_patch_records - before_write.slot_patch_records;
            assert!(canonical_checks > 0);
            assert_eq!(
                after_write.slot_records - before_write.slot_records,
                canonical_checks
            );
            assert!(after_write.slot_projection_rows > before_write.slot_projection_rows);
            close(store, session);

            let (manifest, pages) = canonical_heap(&path);
            let (store, mut session) = attach(&path);
            let snapshot = store.borrow().read_publication(PROFILE).unwrap();
            assert_eq!(snapshot.reconcile(&request, true), result);
            if result == Reconciliation::Absent {
                assert_eq!(manifest, before);
                assert_eq!(pages, original);
                assert_eq!(snapshot.head, head);
                assert!(snapshot.pending.is_empty());
                run(
                    &mut session,
                    "var old, keep; old.tag + (keep === null ? 0 : 10);",
                    "1",
                );
            } else {
                assert!(manifest.slot_count > before.slot_count + SLOTS_PER_PAGE);
                assert_eq!(
                    pages[original.len() - 1].len(),
                    SLOTS_PER_PAGE as usize * SLOT_RECORD_BYTES
                );
                assert!(pages.len() > original.len());
                assert_eq!(manifest.slot_count, reference_count);
                for (page, candidate) in pages.iter().enumerate() {
                    assert_eq!(
                        full_pages.read_slot_page(page as u32).unwrap(),
                        *candidate,
                        "page {page}"
                    );
                }
                assert_eq!(snapshot.frontier, 1);
                assert_eq!(snapshot.transaction, b"sparse growth");
                assert_eq!(snapshot.pending[0].effects, request.effects);
                run(
                    &mut session,
                    "var old, keep, m; old.tag + keep.prev.mark + m.get(1);",
                    "458",
                );
            }
            close(store, session);
        }
    }
}
