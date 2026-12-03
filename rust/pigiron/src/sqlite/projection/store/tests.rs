use std::fs::{self, File};
use std::io::Read;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

const SOURCE: InventorySourceId = InventorySourceId([3; 32]);
const SOURCE_PATH: &str = "authoritative.sqlite";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-projection-scratch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create scratch directory: {error}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn head() -> Head {
    Head {
        format_version: OBJECT_METHODS_FORMAT.into(),
        revision: "original".into(),
        frontier: "19".into(),
        consumer: vec![1, 0, 2],
    }
}

fn point(space: Space) -> PointKey {
    PointKey {
        space,
        key: vec![0, 1, 0xff],
    }
}

#[test]
fn exact_binding_and_no_clobber() {
    let scratch = Scratch::new();
    let path = scratch.0.join("scratch.sqlite");
    let authoritative = scratch.0.join(SOURCE_PATH);
    fs::write(&authoritative, b"authoritative contents").unwrap();
    assert_eq!(
        ProjectionWorkspace::initialize(&authoritative, &authoritative, SOURCE, &head())
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Conflict
    );
    assert_eq!(fs::read(&authoritative).unwrap(), b"authoritative contents");
    let workspace =
        ProjectionWorkspace::initialize(&path, &authoritative, SOURCE, &head()).unwrap();
    drop(workspace);

    let mut changed = head();
    changed.consumer.push(0);
    for (source_path, source, expected) in [
        (authoritative.as_path(), SOURCE, &changed),
        (authoritative.as_path(), InventorySourceId([4; 32]), &head()),
        (Path::new("other.sqlite"), SOURCE, &head()),
    ] {
        assert_eq!(
            ProjectionWorkspace::open(&path, source_path, source, expected)
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Stale
        );
    }
    assert_eq!(
        ProjectionWorkspace::open(&path, &authoritative, SOURCE, &head())
            .unwrap()
            .position(1)
            .unwrap(),
        Some(ProjectionPosition::Start)
    );
}

#[test]
fn relative_source_path_uses_the_native_absolute_binding() {
    let scratch = Scratch::new();
    let workspace_path = scratch.0.join("scratch.sqlite");
    let absolute = std::path::absolute(SOURCE_PATH).unwrap();
    let workspace =
        ProjectionWorkspace::initialize(&workspace_path, SOURCE_PATH, SOURCE, &head()).unwrap();
    workspace.check_binding(&absolute, SOURCE, &head()).unwrap();
    drop(workspace);

    let workspace = ProjectionWorkspace::open(&workspace_path, &absolute, SOURCE, &head()).unwrap();
    workspace.check_binding(&absolute, SOURCE, &head()).unwrap();
}

#[test]
fn insertion_and_bookmark_compare_and_swap_are_atomic() {
    let scratch = Scratch::new();
    let path = scratch.0.join("scratch.sqlite");
    let start = ProjectionPosition::Start;
    let bookmark = ProjectionPosition::Bookmark(vec![1, 2, 3]);
    let later = ProjectionPosition::Bookmark(vec![4, 5]);
    let blocker = point(Space::Heap);
    let other = point(Space::Root);
    let fact = ProjectionFact::CoverageBlocker;
    let mut workspace =
        ProjectionWorkspace::initialize(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    let mut second = ProjectionWorkspace::open(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    assert_eq!(workspace.position(0).unwrap(), None);
    workspace
        .install(&start, &bookmark, Some((&blocker, &fact)))
        .unwrap();
    assert_eq!(second.position_size().unwrap(), 4);
    assert_eq!(second.position(3).unwrap(), None);
    assert!(matches!(
        second.install(&start, &later, Some((&other, &fact))),
        Err(ProjectionError::Store(error)) if error.kind == StoreErrorKind::Conflict
    ));
    assert_eq!(second.staged_fact(&other).unwrap(), None);
    // The state update succeeds first, then the duplicate primary key rejects
    // the insert. Both changes must roll back.
    assert!(second
        .install(&bookmark, &later, Some((&blocker, &fact)))
        .is_err());
    drop(second);
    drop(workspace);

    let mut reopened = ProjectionWorkspace::open(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    assert_eq!(reopened.position(4).unwrap().as_ref(), Some(&bookmark));
    assert_eq!(reopened.staged_fact(&blocker).unwrap(), Some(fact.clone()));
    reopened
        .install(&bookmark, &later, Some((&other, &fact)))
        .unwrap();
    assert_eq!(reopened.first_blocker().unwrap(), Some(other));
    reopened
        .install(&later, &ProjectionPosition::Complete, None)
        .unwrap();
    assert_eq!(
        reopened.position(1).unwrap(),
        Some(ProjectionPosition::Complete)
    );
}

#[test]
fn failed_commit_requires_reopen_before_reusing_the_handle() {
    let scratch = Scratch::new();
    let path = scratch.0.join("scratch.sqlite");
    let mut workspace =
        ProjectionWorkspace::initialize(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    let other = ProjectionWorkspace::open(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    let reader = other.connection.unchecked_transaction().unwrap();
    let _: u8 = reader
        .query_row(
            "SELECT phase FROM projection_state WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();

    let bookmark = ProjectionPosition::Bookmark(vec![1, 2, 3]);
    let blocker = point(Space::Heap);
    let fact = ProjectionFact::CoverageBlocker;
    assert!(matches!(
        workspace.install(&ProjectionPosition::Start, &bookmark, Some((&blocker, &fact))),
        Err(ProjectionError::OutcomeUnknown(error)) if error.kind == StoreErrorKind::Contention
    ));
    reader.rollback().unwrap();
    assert!(matches!(
        workspace.install(
            &ProjectionPosition::Start,
            &bookmark,
            Some((&blocker, &fact))
        ),
        Err(ProjectionError::OutcomeUnknown(_))
    ));
    drop(workspace);
    let workspace = ProjectionWorkspace::open(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    assert_eq!(workspace.staged_fact(&blocker).unwrap(), None);
    assert_eq!(
        workspace.position(1).unwrap(),
        Some(ProjectionPosition::Start)
    );
}

#[test]
fn interrupted_process_recovers_facts_and_position_together() {
    const CHILD_PATH: &str = "PIGIRON_PROJECTION_CRASH_FIXTURE";
    if let Some(path) = std::env::var_os(CHILD_PATH) {
        let workspace = ProjectionWorkspace::open(path, SOURCE_PATH, SOURCE, &head()).unwrap();
        workspace
            .connection
            .execute_batch(
                "PRAGMA cache_size = 4;
             BEGIN IMMEDIATE;
             UPDATE projection_state SET phase = 2, bookmark = NULL;
             WITH RECURSIVE ids(i) AS (
                 VALUES (0) UNION ALL SELECT i + 1 FROM ids WHERE i < 4095
             )
             INSERT INTO projection_fact (space, key, kind)
             SELECT 0, CAST(printf('%032d', i) AS BLOB), 0 FROM ids;",
            )
            .unwrap();
        std::process::exit(71);
    }

    let scratch = Scratch::new();
    let path = scratch.0.join("scratch.sqlite");
    let blocker = point(Space::Execution);
    let fact = ProjectionFact::CoverageBlocker;
    let bookmark = ProjectionPosition::Bookmark(vec![1, 2, 3]);
    let mut workspace =
        ProjectionWorkspace::initialize(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    workspace
        .install(
            &ProjectionPosition::Start,
            &bookmark,
            Some((&blocker, &fact)),
        )
        .unwrap();
    drop(workspace);

    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sqlite::projection::store::tests::interrupted_process_recovers_facts_and_position_together"])
        .env(CHILD_PATH, &path)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(71));
    let mut magic = [0; 8];
    File::open(scratch.0.join("scratch.sqlite-journal"))
        .unwrap()
        .read_exact(&mut magic)
        .unwrap();
    assert_eq!(magic, [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);

    let recovered = ProjectionWorkspace::open(&path, SOURCE_PATH, SOURCE, &head()).unwrap();
    assert_eq!(recovered.position(4).unwrap(), Some(bookmark));
    assert_eq!(recovered.staged_fact(&blocker).unwrap(), Some(fact));
    assert_eq!(recovered.first_blocker().unwrap(), Some(blocker));
}
