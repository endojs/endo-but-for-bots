//! Reopen a private mark workspace over a real, immutable set of guest links.
//! The fixture designates one named root and one ordinary data property per object.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{path::Path, process::Command};

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        classify_point,
        mark::{
            MarkError, MarkSource, MarkWorkspace, NodeId, Progress, SnapshotId, ADVANCING_BUDGET,
        },
        InventoryBudget, InventoryPointProgress, PointEdge, PointRole, SqliteStore,
    },
    store::{
        Head, NextHead, PointKey, Publication, Space, StoreError, StoreErrorKind,
        OBJECT_METHODS_FORMAT,
    },
    vm::{create_object_methods_compartment, evaluate, Evaluation},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

// This fixture assigns one token to one immutable database lineage and revision.
// The exact head is independently verified on every native point read.
const EPOCH: SnapshotId = SnapshotId([17; 32]);
const LATER: SnapshotId = SnapshotId([18; 32]);
const REVISION: &str = "guest-links";
const SOURCE: &str = r#"(function () {
    const a = {}, b = {}, c = {}, dead = {};
    a.link = b; b.link = c; c.link = a; dead.link = dead;
    return [a, b, c, dead];
})();"#;

fn vertex(id: ObjectId) -> NodeId {
    let mut bytes = [0; 32];
    bytes[24..].copy_from_slice(&id.to_bytes());
    NodeId(bytes)
}

fn seed(path: &Path) -> [NodeId; 4] {
    let db = SqliteStore::open(path).unwrap();
    let mut group = db.begin(None).unwrap();
    create_object_methods_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::ObjectMethods;
    let code = compile_artifact_for_profile(SOURCE, profile).unwrap();
    install_for_profile(&mut group, 1, &code, profile).unwrap();
    let Some(Evaluation::Completed(Value::Object(array))) =
        evaluate(&mut group, 1, SOURCE, 100_000).unwrap().1
    else {
        panic!("guest did not construct the fixture")
    };
    let mut heap = Heap::for_initialization(&mut group);
    let ids: [ObjectId; 4] = std::array::from_fn(|i| {
        let Value::Object(id) = heap
            .get_property(array, &[u16::from(b'0') + i as u16])
            .unwrap()
        else {
            panic!("missing guest vertex")
        };
        id
    });
    heap.set_root("mark-test", &Value::Object(ids[0])).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISION.into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: vec![]
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    ids.map(vertex)
}

struct GuestLinks {
    db: SqliteStore,
    head: Head,
    epoch: SnapshotId,
}

impl GuestLinks {
    fn open(dbpath: &Path) -> Self {
        let db = SqliteStore::open(dbpath).unwrap();
        let head = db.snapshot().unwrap().unwrap();
        let epoch = match head.revision.as_str() {
            REVISION => EPOCH,
            "later" => LATER,
            _ => panic!("unexpected guest revision"),
        };
        Self { db, head, epoch }
    }

    fn point(&self, key: PointKey) -> Result<PointRole, StoreError> {
        let result = self.db.inventory_read_point(
            &self.head,
            &key,
            InventoryBudget {
                record_operations: 10,
                logical_bytes: 16384,
            },
        );
        match result.progress? {
            InventoryPointProgress::Point(value) => {
                classify_point(&self.head.format_version, &key, &value)
            }
            _ => Err(StoreError {
                kind: StoreErrorKind::Corrupt,
                diagnostic: "fixture graph point absent".into(),
            }),
        }
    }
    fn successor(edges: &[PointEdge], after: Option<NodeId>) -> Option<NodeId> {
        let [PointEdge::Object(target)] = edges else {
            panic!("fixture must contain one object reference")
        };
        let target = vertex(*target);
        after.is_none_or(|a| target > a).then_some(target)
    }
}
impl MarkSource for GuestLinks {
    fn snapshot(&self) -> SnapshotId {
        self.epoch
    }
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, StoreError> {
        let PointRole::NamedRoot(edges) = self.point(PointKey {
            space: Space::Root,
            key: b"heap:mark-test".to_vec(),
        })?
        else {
            panic!("unexpected root encoding")
        };
        Ok(Self::successor(&edges, after))
    }
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, StoreError> {
        // Format 16 ordinary string-property keys carry the owner and big-endian UTF-16 name.
        let mut key = vec![2];
        key.extend_from_slice(&source.0[24..]);
        key.extend("link".encode_utf16().flat_map(u16::to_be_bytes));
        let PointRole::StringProperty { owner, edges } = self.point(PointKey {
            space: Space::Heap,
            key,
        })?
        else {
            panic!("unexpected descriptor")
        };
        assert_eq!(vertex(owner), source);
        Ok(Self::successor(&edges, after))
    }
}

#[test]
#[ignore = "subprocess entry used by fresh_process_mark_preserves_guest_heap"]
fn mark_process() {
    let dbpath = std::path::PathBuf::from(std::env::var_os("PIGIRON_MARK_SOURCE").unwrap());
    let path = dbpath.with_file_name("marks.sqlite");
    let mode = std::env::var("PIGIRON_MARK_STOP").unwrap();
    if mode == "interrupt-install" {
        // Crash after two scratch writes and before installing the pending entry.
        // A fresh SQLite handle must observe the entire preceding transition.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE; UPDATE mark_state SET cursor = X'ff' WHERE id = 1")
            .unwrap();
        conn.execute(
            "INSERT INTO marked (node) VALUES (?1)",
            [&[0x93_u8; 32][..]],
        )
        .unwrap();
        std::process::exit(0);
    }
    let mut source = GuestLinks::open(&dbpath);
    let mut workspace = MarkWorkspace::open(&path, EPOCH).unwrap();
    let stop = mode == "park";
    for index in 1..=20 {
        let step = workspace
            .step(EPOCH, &mut source, ADVANCING_BUDGET)
            .unwrap();
        assert!(step.work.record_operations <= 8 && step.work.logical_bytes <= 453);
        let progress = step.progress.unwrap();
        if stop && index == 3 {
            // The first pending vertex was removed atomically with selection of its edge cursor.
            assert_eq!(progress, Progress::More);
            std::process::exit(0);
        }
        if progress == Progress::Complete {
            assert!(!stop);
            return;
        }
        assert_eq!(progress, Progress::More);
    }
    panic!("marking three live vertices did not terminate");
}

fn child(path: &Path, mode: &str) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "mark_process", "--ignored", "--nocapture"])
        .env("PIGIRON_MARK_SOURCE", path)
        .env("PIGIRON_MARK_STOP", mode)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{mode}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn fresh_process_mark_preserves_guest_heap() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let ids = seed(&path);
    let guest = GuestLinks::open(&path);
    let original = guest.head.clone();
    assert!(MarkWorkspace::initialize(&path, EPOCH).is_err());
    assert!(MarkWorkspace::open(&path, EPOCH).is_err());
    let scratch = path.with_file_name("marks.sqlite");
    drop(MarkWorkspace::initialize(&scratch, EPOCH).unwrap());
    assert!(MarkWorkspace::initialize(&scratch, EPOCH).is_err());
    assert!(MarkWorkspace::open(&scratch, LATER).is_err());
    child(&path, "park");
    child(&path, "interrupt-install");
    {
        let ws = MarkWorkspace::open(&scratch, EPOCH).unwrap();
        assert!(ws.is_marked(EPOCH, ids[0]).unwrap());
        assert!(!ws.is_marked(EPOCH, ids[1]).unwrap());
        assert!(!ws.is_marked(EPOCH, NodeId([0x93; 32])).unwrap());
    }
    child(&path, "finish");
    let mut ws = MarkWorkspace::open(&scratch, EPOCH).unwrap();
    let mut observed = Vec::new();
    for id in ids {
        observed.push(ws.is_marked(EPOCH, id).unwrap());
    }
    assert_eq!(observed, [true, true, true, false]);
    assert_eq!(guest.db.snapshot().unwrap().unwrap(), original);
    let mut current = GuestLinks::open(&path);
    assert_eq!(current.next_edge(ids[3], None).unwrap(), Some(ids[3]));
    let group = current.db.begin(Some(REVISION)).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "later".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: vec![]
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let mut later = GuestLinks::open(&path);
    assert_eq!(
        ws.step(EPOCH, &mut later, ADVANCING_BUDGET)
            .unwrap()
            .progress,
        Err(MarkError::Stale)
    );
    assert!(ws.is_marked(LATER, ids[0]).is_err());
}
