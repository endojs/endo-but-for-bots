use super::*;
use pigiron::{
    heap::projection::targets::{
        ProjectionObligation, ProjectionObligationRole as Role,
        ProjectionObligationStatus as Status,
    },
    sqlite::{
        projection::{
            verify_next, verify_point, ProjectionCoverageGap,
            ProjectionVerificationBatchProgress as Batch,
            ProjectionVerificationProgress as Progress,
        },
        InventoryWork,
    },
    store::Change,
};

fn object_header(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: cold::heap_key(1, id, &[]),
    }
}

fn publish(db: &SqliteStore, previous: &Head, revision: &str, changes: &[Change]) -> Head {
    let mut group = db.begin(Some(&previous.revision)).unwrap();
    group.stage_group(changes).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: previous.format_version.clone(),
                consumer: previous.consumer.clone(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    db.snapshot().unwrap().unwrap()
}

fn slot_verdict(
    db: &SqliteStore,
    head: &Head,
    ids: &[ObjectId; 5],
    getter_status: Status,
    setter_status: Status,
) -> InventoryWork {
    let [root, _, _, getter, setter] = *ids;
    let key = property(root, "slot");
    let step = verify_point(db, head, &key, GRANT);
    assert!(step.work.record_operations <= GRANT.record_operations);
    assert_eq!(step.work.fullscan_steps, 0);
    assert_eq!(step.work.sorts, 0);
    let Progress::Point {
        fact,
        outcomes,
        coverage_gaps,
    } = step.progress.unwrap()
    else {
        panic!("missing guest descriptor")
    };
    assert_eq!(
        fact,
        ProjectionFact::Property {
            owner: root,
            key: ProjectionPropertyKey::String("slot".encode_utf16().collect()),
            kind: ProjectionDescriptorKind::Accessor {
                getter: true,
                setter: true
            },
            edges: vec![
                ProjectionEdge::Object(getter),
                ProjectionEdge::Object(setter)
            ],
        }
    );
    assert_eq!(coverage_gaps, vec![ProjectionCoverageGap::OwnKeyIndex]);
    let expected: Vec<_> = [
        (Role::DescriptorOwner, root, Status::HeaderPresent),
        (Role::Getter, getter, getter_status),
        (Role::Setter, setter, setter_status),
    ]
    .into_iter()
    .map(|(role, id, state)| {
        (
            ProjectionObligation {
                role,
                target: ProjectionEdge::Object(id),
            },
            state,
        )
    })
    .collect();
    assert_eq!(outcomes, expected);
    step.work
}

#[test]
fn guest_accessor_checks_survive_reopen_and_report_each_broken_reference() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let writer = SqliteStore::open(&path).unwrap();
    let ids = seed(&writer);
    drop(writer);
    let db = SqliteStore::open(&path).unwrap();
    let original = db.snapshot().unwrap().unwrap();
    let work = slot_verdict(
        &db,
        &original,
        &ids,
        Status::HeaderPresent,
        Status::HeaderPresent,
    );

    // This unrelated, valid string root is larger than the entire verification grant.
    let mut group = db.begin(Some(&original.revision)).unwrap();
    Heap::for_initialization(&mut group)
        .set_root("unrelated", &Value::String(vec![0x61; 60_000]))
        .unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "bulk".into(),
                format_version: original.format_version.clone(),
                consumer: original.consumer.clone()
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let bulk = db.snapshot().unwrap().unwrap();
    let key = property(ids[0], "slot");
    assert!(work.logical_bytes < 120_000);
    let exact = InventoryBudget {
        record_operations: work.record_operations,
        logical_bytes: work.logical_bytes,
    };
    assert!(matches!(
        verify_point(&db, &bulk, &key, exact).progress.unwrap(),
        Progress::Point { .. }
    ));
    let bulk_work = slot_verdict(
        &db,
        &bulk,
        &ids,
        Status::HeaderPresent,
        Status::HeaderPresent,
    );
    assert_eq!(work.record_operations, bulk_work.record_operations);
    assert_eq!(work.logical_bytes, bulk_work.logical_bytes);
    assert!(
        matches!(verify_point(&db,&original,&key,GRANT).progress, Err(e) if e.kind == StoreErrorKind::Stale)
    );

    // Commit two independently broken headers in a disposable copy of guest state.
    // The getter now has a valid ordinary header. The setter has no header at all.
    let broken = publish(
        &db,
        &bulk,
        "bad1",
        &[
            Change::Put(object_header(ids[3]), vec![1]),
            Change::Delete(object_header(ids[4])),
        ],
    );
    drop(db);
    let db = SqliteStore::open(&path).unwrap();
    slot_verdict(
        &db,
        &broken,
        &ids,
        Status::NotCallable,
        Status::MissingHeader,
    );
    assert_eq!(
        verify_point(&db, &broken, &object_header(ids[4]), GRANT)
            .progress
            .unwrap(),
        Progress::Missing
    );
    assert_eq!(db.snapshot().unwrap().unwrap(), broken);
}

#[test]
#[ignore = "fresh-process entry for resumable projection verification"]
fn verify_child() {
    let path = std::env::var_os("PIGIRON_GUEST_VERIFICATION").unwrap();
    let path = Path::new(&path);
    let db = SqliteStore::open(path).unwrap();
    let head = db.snapshot().unwrap().unwrap();
    let mut workspace =
        ProjectionWorkspace::open(path.with_file_name("headers.sqlite"), path, ID, &head).unwrap();
    for _ in 0..7 {
        assert_eq!(
            verify_next(&db, &mut workspace, &head, ID, GRANT)
                .progress
                .unwrap(),
            Batch::Point
        );
    }
    std::process::exit(0);
}

#[test]
fn broken_accessor_receipt_survives_process_exit_and_is_bound_to_its_head() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let scratch = path.with_file_name("headers.sqlite");
    let db = SqliteStore::open(&path).unwrap();
    let ids = seed(&db);
    let original = db.snapshot().unwrap().unwrap();
    let head = publish(
        &db,
        &original,
        "bad1",
        &[
            Change::Put(object_header(ids[3]), vec![1]),
            Change::Delete(object_header(ids[4])),
        ],
    );
    let mut workspace = ProjectionWorkspace::initialize(&scratch, &path, ID, &head).unwrap();
    assert_eq!(
        verify_next(&db, &mut workspace, &head, ID, GRANT)
            .progress
            .unwrap(),
        Batch::IngestIncomplete
    );
    let mut points = 0;
    loop {
        match advance(&db, &mut workspace, &head) {
            ProjectionProgress::Point => points += 1,
            ProjectionProgress::RangeBoundary => (),
            ProjectionProgress::ScanExhausted => break,
            ProjectionProgress::Deferred => unreachable!(),
        }
    }
    drop(workspace);
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "header_checks::verify_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_GUEST_VERIFICATION", &path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut workspace = ProjectionWorkspace::open(&scratch, &path, ID, &head).unwrap();
    let mut checked = 7;
    loop {
        let step = verify_next(&db, &mut workspace, &head, ID, GRANT);
        assert!(step.work.record_operations <= GRANT.record_operations);
        assert!(step.work.logical_bytes <= GRANT.logical_bytes);
        match step.progress.unwrap() {
            Batch::Point => checked += 1,
            Batch::ScanExhausted => break,
            other => panic!("unexpected verification progress {other:?}"),
        }
    }
    assert_eq!(checked, points);
    assert_eq!(db.snapshot().unwrap().unwrap(), head);
    drop(workspace);
    let mut workspace = ProjectionWorkspace::open(&scratch, &path, ID, &head).unwrap();
    let receipt = workspace
        .staged_verification(&property(ids[0], "slot"))
        .unwrap()
        .unwrap();
    assert_eq!(
        receipt.outcomes,
        vec![
            (Role::DescriptorOwner, Status::HeaderPresent),
            (Role::Getter, Status::NotCallable),
            (Role::Setter, Status::MissingHeader)
        ]
    );
    assert_eq!(
        receipt.coverage_gaps,
        vec![ProjectionCoverageGap::OwnKeyIndex]
    );
    publish(&db, &head, "done", &[]);
    assert!(
        matches!(verify_next(&db,&mut workspace,&head,ID,GRANT).progress,
        Err(ProjectionError::Store(error)) if error.kind == StoreErrorKind::Stale)
    );
}
