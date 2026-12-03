//! Reopen an incremental private projection over a real guest checkpoint.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::{path::Path, process::Command};

use pigiron::{
    heap::{
        projection::{
            classify_projection_point, ProjectionClassification, ProjectionDescriptorKind,
            ProjectionEdge, ProjectionFact, ProjectionPropertyKey,
        },
        Heap, ObjectId, Value,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        projection::{ingest_next, ProjectionError, ProjectionProgress, ProjectionWorkspace},
        InventoryBudget, InventoryProgress, InventorySourceId, SqliteStore,
    },
    store::{Head, NextHead, PointKey, Publication, Space, StoreErrorKind, OBJECT_METHODS_FORMAT},
    vm::{create_object_methods_compartment, evaluate, Evaluation},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const ID: InventorySourceId = InventorySourceId([0x3a; 32]);
const GRANT: InventoryBudget = InventoryBudget {
    record_operations: 64,
    logical_bytes: 2 * 1024 * 1024,
};

const SCRIPT: &str = r#"(function () {
    const root = {}, child = {}, garbage = {};
    root.child = child;
    child.back = root;
    garbage.back = garbage;
    const getter = function () { return child; };
    const setter = function (value) { child.last = value; };
    Object.defineProperty(root, "slot", {get: getter, set: setter});
    Object.defineProperty(root, "onlySet", {set: setter});
    return [root, child, garbage, getter, setter];
})();"#;

fn seed(db: &SqliteStore) -> [ObjectId; 5] {
    let mut group = db.begin(None).unwrap();
    create_object_methods_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::ObjectMethods;
    let code = compile_artifact_for_profile(SCRIPT, profile).unwrap();
    install_for_profile(&mut group, 1, &code, profile).unwrap();
    let Some(Evaluation::Completed(Value::Object(array))) =
        evaluate(&mut group, 1, SCRIPT, 100_000).unwrap().1
    else {
        panic!("fixture guest failed")
    };
    let mut heap = Heap::for_initialization(&mut group);
    let ids = std::array::from_fn(|i| {
        let Value::Object(id) = heap
            .get_property(array, &[u16::from(b'0') + i as u16])
            .unwrap()
        else {
            panic!("fixture guest omitted object {i}")
        };
        id
    });
    heap.set_root("projection-guest", &Value::Object(ids[0]))
        .unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "seed".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: vec![7, 3],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    ids
}

fn advance(db: &SqliteStore, ws: &mut ProjectionWorkspace, head: &Head) -> ProjectionProgress {
    let step = ingest_next(db, ws, head, ID, GRANT);
    assert!(step.work.record_operations <= GRANT.record_operations);
    assert!(step.work.logical_bytes <= GRANT.logical_bytes);
    assert_eq!(step.work.fullscan_steps, 0);
    let progress = step.progress.unwrap();
    assert_ne!(progress, ProjectionProgress::Deferred);
    progress
}

#[test]
#[ignore = "child process for projection restart fixture"]
fn projection_child() {
    let path = std::env::var_os("PIGIRON_PROJECTION_GUEST").unwrap();
    let db = SqliteStore::open(&path).unwrap();
    let head = db.snapshot().unwrap().unwrap();
    let path = Path::new(&path);
    let scratch = path.with_file_name("projection.sqlite");
    let mut ws = ProjectionWorkspace::open(&scratch, path, ID, &head).unwrap();
    let mut points = 0;
    while points < 3 {
        match advance(&db, &mut ws, &head) {
            ProjectionProgress::Point => points += 1,
            ProjectionProgress::RangeBoundary => (),
            other => panic!("unexpected early progress {other:?}"),
        }
    }
    // Terminate without dropping the scanner or the guest database connection.
    std::process::exit(0);
}

fn property(owner: ObjectId, name: &str) -> PointKey {
    let name: Vec<_> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    PointKey {
        space: Space::Heap,
        key: cold::heap_key(2, owner, &name),
    }
}

#[test]
fn reopened_scan_covers_each_canonical_point_and_preserves_guest_links() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let scratch = path.with_file_name("projection.sqlite");
    let db = SqliteStore::open(&path).unwrap();
    let ids = seed(&db);
    let head = db.snapshot().unwrap().unwrap();
    drop(ProjectionWorkspace::initialize(&scratch, &path, ID, &head).unwrap());
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "projection_child", "--ignored", "--nocapture"])
        .env("PIGIRON_PROJECTION_GUEST", &path)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );

    let mut ws = ProjectionWorkspace::open(&scratch, &path, ID, &head).unwrap();
    let mut staged = 3;
    loop {
        match advance(&db, &mut ws, &head) {
            ProjectionProgress::Point => staged += 1,
            ProjectionProgress::RangeBoundary => (),
            ProjectionProgress::ScanExhausted => break,
            ProjectionProgress::Deferred => unreachable!(),
        }
    }
    assert_eq!(
        advance(&db, &mut ws, &head),
        ProjectionProgress::ScanExhausted
    );
    let mut cursor = None;
    let mut canonical = 0;
    loop {
        match db
            .inventory_next(&head, cursor.as_ref(), GRANT)
            .progress
            .unwrap()
        {
            InventoryProgress::Point {
                cursor: next,
                value,
            } => {
                let key = next.key().unwrap();
                let ProjectionClassification::Fact(expected) =
                    classify_projection_point(&head.format_version, key, &value, usize::MAX)
                        .unwrap()
                else {
                    panic!("unlimited evidence classification deferred")
                };
                assert_eq!(ws.staged_fact(key).unwrap(), Some(expected));
                canonical += 1;
                cursor = Some(next);
            }
            InventoryProgress::RangeBoundary(next) => cursor = Some(next),
            InventoryProgress::Exhausted => break,
            InventoryProgress::Deferred => panic!("fixture exceeded grant"),
        }
    }
    assert_eq!(staged, canonical);
    let blocked = ws.first_blocker().unwrap().unwrap();
    assert_eq!(
        ws.staged_fact(&blocked).unwrap(),
        Some(ProjectionFact::CoverageBlocker)
    );
    let [root, child, garbage, getter, setter] = ids;
    use ProjectionDescriptorKind::{Accessor, Data};
    for (owner, name, kind, targets) in [
        (root, "child", Data, vec![child]),
        (
            root,
            "slot",
            Accessor {
                getter: true,
                setter: true,
            },
            vec![getter, setter],
        ),
        (
            root,
            "onlySet",
            Accessor {
                getter: false,
                setter: true,
            },
            vec![setter],
        ),
        (child, "back", Data, vec![root]),
        (garbage, "back", Data, vec![garbage]),
    ] {
        assert_eq!(
            ws.staged_fact(&property(owner, name)).unwrap(),
            Some(ProjectionFact::Property {
                owner,
                key: ProjectionPropertyKey::String(name.encode_utf16().collect()),
                kind,
                edges: targets.into_iter().map(ProjectionEdge::Object).collect(),
            })
        );
    }
    assert_eq!(
        ws.staged_fact(&PointKey {
            space: Space::Root,
            key: b"heap:projection-guest".to_vec()
        })
        .unwrap(),
        Some(ProjectionFact::NamedRoot {
            name: "projection-guest".into(),
            edges: vec![ProjectionEdge::Object(root)]
        })
    );
    assert_eq!(db.snapshot().unwrap().unwrap(), head);
    let group = db.begin(Some("seed")).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "succeeding".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    assert!(
        matches!(ingest_next(&db, &mut ws, &head, ID, GRANT).progress,
        Err(ProjectionError::Store(error)) if error.kind == StoreErrorKind::Stale)
    );
}

#[path = "projection_guest/header_checks.rs"]
mod header_checks;
