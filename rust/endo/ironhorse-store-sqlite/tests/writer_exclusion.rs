//! While a SQLite heap store is open, its `locking_mode=EXCLUSIVE` keeps
//! every other writer out: the single-writer premise the store-seam
//! design's trust model rests on, rather than any check of what the store
//! holds. Closed, the file takes any writer.

mod common;

use std::process::Command;

use common::TempDir;
use ironhorse_snapshot::machine::{begin_store_session, checkpoint_to_store, MachineSnapshot};
use ironhorse_snapshot::store::{
    image_to_batch_unchecked, validate_store_content, CommitToken, HeapStore, HeapStoreCommit,
    StoreManifest,
};
use ironhorse_snapshot::Signature;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::Interp;

fn sig() -> Signature {
    Signature::new("ironhorse-worker-v1")
}

const PROG_A: [u8; 44] = [
    0x0b, 0x00, 0x4b, 0xe0, 0x38, 0x00, 0x00, 0x2e, 0x13, 0x0b, 0x01, 0x9e, 0x01, 0x86, 0x01, 0x00,
    0x02, 0x00, 0xe6, 0x01, 0x92, 0x5c, 0x01, 0x72, 0x01, 0x01, 0xbb, 0x44, 0x58, 0x92, 0x42, 0xe0,
    0x89, 0x02, 0x00, 0x72, 0x04, 0x28, 0x72, 0x05, 0xab, 0x01, 0xbb, 0xa9,
];

/// Epochs 1 and 2 through the machine path, returning the live store and
/// the machine's image for hand-built successor batches.
fn two_epochs(
    path: &std::path::Path,
) -> (SqliteHeapStore, ironhorse_snapshot::image::MachineImage) {
    let mut store = SqliteHeapStore::open(path).unwrap();
    let mut m = Interp::new();
    assert!(m.run(&PROG_A).completed);
    let mut session = begin_store_session(m, &sig(), &mut store)
        .map_err(|(_, e)| e)
        .expect("begin");
    assert!(session.machine_mut().run(&PROG_A).completed);
    assert_eq!(
        checkpoint_to_store(&mut session, &sig(), &mut store).unwrap(),
        2
    );
    let image = session
        .machine()
        .snapshot_image_for_testing(&sig())
        .expect("gated image");
    (store, image)
}

/// Rewrite a stored slot-page row in place through a second connection.
/// Succeeds only between opens.
fn write_at_rest(path: &std::path::Path) -> Result<(), rusqlite::Error> {
    let raw = rusqlite::Connection::open(path)?;
    raw.busy_timeout(std::time::Duration::from_millis(100))?;
    let n = raw.execute("UPDATE slot_pages SET bytes = bytes WHERE page = 0", [])?;
    assert_eq!(n, 1, "the fixture row exists");
    Ok(())
}

fn assert_writer_excluded(path: &std::path::Path) {
    match write_at_rest(path) {
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::DatabaseBusy => {}
        other => panic!("expected the EXCLUSIVE lock to refuse the writer, got {other:?}"),
    }
}

#[test]
fn an_open_store_excludes_other_writers() {
    let dir = TempDir::new("ih-sqlite-writer-exclusion");
    let path = dir.join("heap.sqlite");
    let (mut store, image) = two_epochs(&path);

    // Open: the second connection cannot write at all.
    assert_writer_excluded(&path);

    let batch3 = image_to_batch_unchecked(&image, 3, store.manifest().unwrap().token);
    store.commit(&batch3).expect("commit");
    validate_store_content(&store, &sig()).expect("the store stays valid");
    store.close().unwrap();

    // Closed, the file takes any writer.
    write_at_rest(&path).expect("closed store accepts the writer");
}

#[test]
fn a_clean_reopen_keeps_the_wal_index_in_memory() {
    let dir = TempDir::new("ih-sqlite-private-wal-index");
    let path = dir.join("heap.sqlite");
    let shm = dir.join("heap.sqlite-shm");
    let wal = dir.join("heap.sqlite-wal");
    let (store, image) = two_epochs(&path);
    let published = store.manifest().unwrap();
    store.close().unwrap();
    assert!(!shm.exists());
    assert!(!wal.exists());

    let mut store = SqliteHeapStore::open(&path).unwrap();
    assert!(
        !shm.exists(),
        "opening a closed heap created a shared WAL index"
    );
    assert_eq!(store.manifest().unwrap(), published);
    assert_writer_excluded(&path);

    let batch = image_to_batch_unchecked(&image, 3, published.token);
    store.commit(&batch).unwrap();
    assert!(!shm.exists(), "checkpointing created a shared WAL index");
    store.close().unwrap();
    assert!(!shm.exists());
    assert!(!wal.exists());

    let reopened = SqliteHeapStore::open(&path).unwrap();
    assert_eq!(reopened.manifest().unwrap(), batch.manifest);
    validate_store_content(&reopened, &sig()).unwrap();
    reopened.close().unwrap();
}

#[test]
fn recovers_a_committed_wal_from_a_previous_shared_memory_writer() {
    const HEAP_PATH: &str = "IRONHORSE_SHARED_MEMORY_WRITER_HEAP";
    const COMMITTED: i32 = 77;
    if let Some(path) = std::env::var_os(HEAP_PATH) {
        let mut legacy = rusqlite::Connection::open(path).unwrap();
        // The previous initializer read the database before setting EXCLUSIVE.
        let bytes: Vec<u8> = legacy
            .query_row("SELECT value FROM meta WHERE key = 'manifest'", [], |row| {
                row.get(0)
            })
            .unwrap();
        let mut manifest = StoreManifest::decode(&bytes).unwrap();
        manifest.epoch += 1;
        manifest.token = CommitToken([3; 16]);
        legacy
            .pragma_update(None, "locking_mode", "EXCLUSIVE")
            .unwrap();
        legacy.pragma_update(None, "synchronous", "FULL").unwrap();
        let tx = legacy.transaction().unwrap();
        // Commit a successor over the same heap rows and their same edge index.
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'manifest'",
            [manifest.encode()],
        )
        .unwrap();
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'edge_pairs_epoch'",
            [manifest.epoch.to_be_bytes()],
        )
        .unwrap();
        tx.commit().unwrap();
        // Leave both sidecars in place as if the writer exited before its fold.
        std::process::exit(COMMITTED);
    }

    let dir = TempDir::new("ih-sqlite-recover-shared-wal-index");
    let path = dir.join("heap.sqlite");
    let (store, _) = two_epochs(&path);
    let mut successor = store.manifest().unwrap();
    successor.epoch += 1;
    successor.token = CommitToken([3; 16]);
    store.close().unwrap();
    let closed = std::fs::read(&path).unwrap();

    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "recovers_a_committed_wal_from_a_previous_shared_memory_writer",
        ])
        .env(HEAP_PATH, &path)
        .output()
        .unwrap();
    assert_eq!(
        child.status.code(),
        Some(COMMITTED),
        "predecessor failed to leave a committed WAL: {}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
    assert!(dir.join("heap.sqlite-shm").exists());
    assert!(dir.join("heap.sqlite-wal").metadata().unwrap().len() > 0);
    assert_eq!(std::fs::read(&path).unwrap(), closed);

    let store = SqliteHeapStore::open(&path).unwrap();
    assert_eq!(store.manifest().unwrap(), successor);
    validate_store_content(&store, &sig()).unwrap();
    assert_writer_excluded(&path);
    store.close().unwrap();
    assert!(!dir.join("heap.sqlite-wal").exists());

    let reopened = SqliteHeapStore::open(&path).unwrap();
    assert_eq!(reopened.manifest().unwrap(), successor);
    reopened.close().unwrap();
}
