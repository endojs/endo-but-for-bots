use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use rusqlite::params;

use crate::{
    heap::{regexp::LAST_INDEX, Heap, ObjectKind, Value},
    sqlite::{InventoryBudget, InventoryPointProgress, InventoryWork},
    store::{Change, NextHead, PointKey, Publication, Space, StoreGroup},
};

use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        loop {
            let dir = env::temp_dir().join(format!(
                "pigiron-regexp-proof-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }

    fn db(&self) -> PathBuf {
        self.0.join("heap.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn generate(group: &mut impl StoreGroup, another: usize) -> ObjectId {
    generate_with_pattern(group, another, &[0x61], b"ig")
}

fn generate_with_pattern(
    group: &mut impl StoreGroup,
    another: usize,
    pattern: &[u16],
    flags: &[u8],
) -> ObjectId {
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(group);
    let mut id = None;
    for _ in 0..=another {
        let reservation = heap.reserve_regexp(Value::Null).unwrap();
        let created = heap.install_regexp(reservation, pattern, flags).unwrap();
        heap.set_property(created, LAST_INDEX, &Value::Number(0.0))
            .unwrap();
        id.get_or_insert(created);
    }
    for _ in 0..another {
        heap.allocate(ObjectKind::Ordinary).unwrap();
    }
    group.finish_delivery().unwrap();
    id.unwrap()
}

fn commit(group: impl StoreGroup, revision: &str) -> Publication {
    let format_version = group.checkpoint_format().into();
    group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    )
}

fn fixture(another: usize) -> (Fixture, ObjectId) {
    profile_fixture(another, ScriptProfile::RegExp43)
}

fn select_profile(group: &mut impl StoreGroup, profile: ScriptProfile) {
    match profile {
        ScriptProfile::RegExp43 => group.enable_regexp_format().unwrap(),
        ScriptProfile::RegExpLookahead44 => group.enable_regexp_lookahead_format().unwrap(),
        ScriptProfile::RegExpProperties54 => group.enable_regexp_properties_format().unwrap(),
        ScriptProfile::StringFromCodePoint55 => {
            group.enable_string_from_code_point_format().unwrap()
        }
        ScriptProfile::AssignmentPatterns => group.enable_assignment_patterns_format().unwrap(),
        _ => panic!("unexpected fixture profile {profile:?}"),
    }
}

fn profile_fixture(another: usize, profile: ScriptProfile) -> (Fixture, ObjectId) {
    let fixture = Fixture::new();
    let id = populate_fixture(&fixture, another, profile);
    (fixture, id)
}

fn populate_fixture(fixture: &Fixture, another: usize, profile: ScriptProfile) -> ObjectId {
    let store = SqliteStore::open(fixture.db()).unwrap();
    let mut group = store.begin(None).unwrap();
    select_profile(&mut group, profile);
    let id = if profile.supports_regexp_properties() {
        let pattern = r"\p{Ll}".encode_utf16().collect::<Vec<_>>();
        generate_with_pattern(&mut group, another, &pattern, b"igu")
    } else {
        generate(&mut group, another)
    };
    assert!(matches!(commit(group, "base"), Publication::Committed(_)));
    id
}

fn companion(prefix: &[u8], id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [prefix, &id.to_bytes()].concat(),
    }
}

fn descriptor(id: ObjectId, tag: u8, property_tag: Option<u8>) -> PointKey {
    let mut key = object_key(id, tag);
    key.key.extend(property_tag);
    key.key
        .extend(LAST_INDEX.iter().flat_map(|unit| unit.to_be_bytes()));
    key
}

fn slot(id: ObjectId, position: u64) -> PointKey {
    let mut key = object_key(id, 11);
    key.key.extend(position.to_be_bytes());
    key
}

fn allocation() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: b"object".to_vec(),
    }
}

fn assert_rejected(publication: Publication) {
    assert!(
        matches!(publication, Publication::Failed(ref error) if error.kind == StoreErrorKind::Corrupt),
        "{publication:?}"
    );
}

#[test]
fn exact_committed_point_respects_regexp_admission_and_budget() {
    for encoding in [None, Some("UTF-16le")] {
        check_committed_point_proof(encoding);
    }
}

fn check_committed_point_proof(encoding: Option<&str>) {
    use InventoryPointProgress::{Deferred, Point};

    let fixture = Fixture::new();
    if let Some(encoding) = encoding {
        let connection = Connection::open(fixture.db()).unwrap();
        connection
            .pragma_update(None, "encoding", encoding)
            .unwrap();
        connection
            .execute_batch("CREATE TABLE scratch (id INTEGER); DROP TABLE scratch")
            .unwrap();
        let on_disk = Connection::open(fixture.db()).unwrap();
        let observed = on_disk
            .pragma_query_value(None, "encoding", |row| row.get::<_, String>(0))
            .unwrap();
        assert_eq!(observed, encoding);
    }
    let id = populate_fixture(&fixture, 0, ScriptProfile::StringFromCodePoint55);
    let store = SqliteStore::open(fixture.db()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let key = object_key(id, 1);
    let full = InventoryBudget {
        record_operations: 16,
        logical_bytes: 65536,
    };
    let read = |budget| store.read_committed_point(&head, &key, budget);
    let step = read(full);
    assert_eq!(step.progress, Ok(Point(vec![regexp::OBJECT_TAG])));
    assert_eq!(step.work.record_operations, 9);
    assert_eq!(step.work.fullscan_steps, 0);
    assert!(step.work.schema_fullscan_steps > 0);
    assert_eq!(step.work.sorts, 0);
    assert_eq!(step.work.autoindex_rows, 0);

    let exact = InventoryBudget {
        record_operations: step.work.record_operations,
        logical_bytes: step.work.logical_bytes,
    };
    assert_eq!(read(exact).progress, step.progress);
    let capped = store.read_committed_point_bounded(&head, &key, exact, Some(0));
    assert_eq!(capped.progress.unwrap_err().kind, StoreErrorKind::Corrupt);
    assert_eq!(capped.work.logical_bytes, exact.logical_bytes - 1);
    for budget in [
        InventoryBudget {
            record_operations: exact.record_operations - 1,
            ..exact
        },
        InventoryBudget {
            logical_bytes: exact.logical_bytes - 1,
            ..exact
        },
    ] {
        let short = read(budget);
        assert_eq!(short.progress, Ok(Deferred));
        assert!(short.work.record_operations <= budget.record_operations);
        assert!(short.work.logical_bytes <= budget.logical_bytes);
    }
    let empty = read(InventoryBudget::default());
    assert_eq!(empty.progress, Ok(Deferred));
    assert_eq!(empty.work, InventoryWork::default());

    let connection = Connection::open(fixture.db()).unwrap();
    for mutation in [
        "UPDATE pigiron_regexp_dirty SET prior = zeroblob(1048576) WHERE kind = 4",
        "DELETE FROM pigiron_regexp_dirty WHERE kind = 4",
    ] {
        connection.execute(mutation, []).unwrap();
        let broken = read(exact);
        assert_eq!(broken.progress.unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_eq!(broken.work.record_operations, 8);
        assert_eq!(broken.work.fullscan_steps, 0);
        assert!(broken.work.logical_bytes < exact.logical_bytes);
    }
}

#[test]
fn committed_read_session_keeps_one_wal_snapshot_across_publication() {
    let (fixture, id) = profile_fixture(0, ScriptProfile::StringFromCodePoint55);
    let reader = SqliteStore::open(fixture.db()).unwrap();
    let writer = SqliteStore::open(fixture.db()).unwrap();
    let head = reader.snapshot().unwrap().unwrap();
    let key = descriptor(id, 2, None);
    let ample = InventoryBudget {
        record_operations: 16,
        logical_bytes: 65536,
    };
    let first = reader.read_committed_point(&head, &key, ample);
    let old = first.progress.unwrap();
    let InventoryPointProgress::Point(bytes) = &old else {
        panic!("expected lastIndex descriptor");
    };
    let exact = InventoryBudget {
        record_operations: first.work.record_operations + 1,
        logical_bytes: first.work.logical_bytes + 9 + key.key.len() as u64 + bytes.len() as u64,
    };
    let (result, work) =
        reader.with_committed_read::<()>(&head, InventoryBudget::default(), |_| {
            panic!("zero allowance called the read closure")
        });
    assert_eq!(result, Ok(None));
    assert_eq!(work, InventoryWork::default());

    let (result, short_work) = reader.with_committed_read::<()>(
        &head,
        InventoryBudget {
            record_operations: 7,
            ..ample
        },
        |_| panic!("short proof allowance called the read closure"),
    );
    assert_eq!(result, Ok(None));
    assert_eq!(short_work.record_operations, 6);

    let (result, work) = reader.with_committed_read(&head, exact, |session| {
        assert_eq!(session.read_point(&key, None)?, old);
        let mut group = writer.begin(Some(&head.revision)).unwrap();
        group.begin_delivery().unwrap();
        Heap::new(&mut group)
            .set_property(id, LAST_INDEX, &Value::Number(3.0))
            .unwrap();
        group.finish_delivery().unwrap();
        assert!(matches!(commit(group, "new"), Publication::Committed(_)));
        session.read_point(&key, None)
    });

    assert_eq!(result.unwrap().as_ref(), Some(&old));
    assert_eq!(work.record_operations, exact.record_operations);
    assert_eq!(work.logical_bytes, exact.logical_bytes);
    assert_eq!(work.schema_fullscan_steps, first.work.schema_fullscan_steps);
    assert_eq!(work.fullscan_steps, 0);

    let (result, work) = reader.with_committed_read::<()>(&head, ample, |_| {
        panic!("stale head called the read closure")
    });
    assert_eq!(result.unwrap_err().kind, StoreErrorKind::Stale);
    assert_eq!(work.record_operations, 2);
    let new = reader.snapshot().unwrap().unwrap();
    assert_eq!(new.revision, "new");
    let visible = reader
        .read_committed_point(&new, &key, ample)
        .progress
        .unwrap();
    assert!(matches!(visible, InventoryPointProgress::Point(_)));
    assert_ne!(visible, old);
}

#[test]
fn clean_open_and_last_index_publication_are_constant_with_unrelated_instances() {
    for profile in [
        ScriptProfile::RegExp43,
        ScriptProfile::RegExpLookahead44,
        ScriptProfile::RegExpProperties54,
    ] {
        compare_unrelated_instances(profile);
    }
}

fn compare_unrelated_instances(profile: ScriptProfile) {
    let mut baseline = None;
    for unrelated in [0, 128] {
        let (fixture, id) = profile_fixture(unrelated, profile);
        let store = SqliteStore::open(fixture.db()).unwrap();
        let opened = store.work();
        let opened_schema = store.regexp_schema_work();
        let mut group = store.begin(Some("base")).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        heap.set_property(id, LAST_INDEX, &Value::Number(7.0))
            .unwrap();
        group.finish_delivery().unwrap();
        assert!(matches!(commit(group, "item"), Publication::Committed(_)));
        let published = store.work();
        let published_schema = store.regexp_schema_work();
        assert_eq!(opened_schema.statements, 4);
        assert_eq!(published_schema.statements, 8);
        assert!(opened_schema.vm_steps > 0 && opened.vm_steps > opened_schema.vm_steps);
        assert!(published_schema.vm_steps > 0 && published.vm_steps > published_schema.vm_steps);
        assert_eq!(opened.fullscan_steps, 0);
        assert_eq!(published.fullscan_steps, 0);
        if let Some(previous) = baseline {
            assert_eq!(
                (opened, published, opened_schema, published_schema),
                previous
            );
        }
        baseline = Some((opened, published, opened_schema, published_schema));
        println!(
            "{profile:?}, {unrelated} unrelated RegExps: open {opened:?} RegExp schema {opened_schema:?}; \
             publication {published:?} RegExp schema {published_schema:?}"
        );
    }
}

#[test]
fn ordinary_property_insert_and_overwrite_work_by_profile() {
    const PROPERTIES: u64 = 100;
    let mut observed = Vec::new();
    for profile in [
        ScriptProfile::AssignmentPatterns,
        ScriptProfile::RegExp43,
        ScriptProfile::RegExpLookahead44,
    ] {
        let fixture = Fixture::new();
        let store = SqliteStore::open(fixture.db()).unwrap();
        let mut group = store.begin(None).unwrap();
        select_profile(&mut group, profile);
        let owner = Heap::for_initialization(&mut group)
            .allocate(ObjectKind::Ordinary)
            .unwrap();
        assert!(matches!(commit(group, "base"), Publication::Committed(_)));

        let store = SqliteStore::open(fixture.db()).unwrap();
        let mut group = store.begin(Some("base")).unwrap();
        let mut writes = Vec::new();
        for value in [11.0, 22.0] {
            group.begin_delivery().unwrap();
            let before = store.work();
            let mut heap = Heap::new(&mut group);
            for index in 0..PROPERTIES {
                let key = format!("property{index}")
                    .encode_utf16()
                    .collect::<Vec<_>>();
                heap.set_property(owner, &key, &Value::Number(value))
                    .unwrap();
            }
            let after = store.work();
            assert_eq!(after.fullscan_steps, before.fullscan_steps);
            let steps = after.vm_steps - before.vm_steps;
            assert!(steps > 0);
            writes.push((after.written_records - before.written_records, steps));
            group.finish_delivery().unwrap();
        }
        let format = group.checkpoint_format().to_owned();
        let before = store.work();
        assert!(matches!(
            commit(group, "written"),
            Publication::Committed(_)
        ));
        let after = store.work();
        let commit_steps = after.vm_steps - before.vm_steps;
        assert_eq!(after.fullscan_steps, before.fullscan_steps);
        println!(
            "profile {format}, {PROPERTIES} ordinary writes: insert {:?}, overwrite {:?}; \
             publication {commit_steps} VM steps (insert and overwrite report records, VM steps)",
            writes[0], writes[1],
        );
        observed.push((writes, commit_steps));
    }
    assert_eq!(observed[1], observed[2]);
    for (prior, current) in observed[0].0.iter().zip(&observed[1].0) {
        assert_eq!(prior.0, current.0);
    }
}

#[test]
fn rejected_publications_preserve_the_previous_verified_head() {
    let (fixture, id) = fixture(1);
    let store = SqliteStore::open(fixture.db()).unwrap();
    let source = companion(regexp::SOURCE_PREFIX, id);
    let header = companion(regexp::HEADER_PREFIX, id);
    let last_index = descriptor(id, 2, None);
    let enumerable = descriptor(id, 22, None);
    let position = descriptor(id, 12, Some(2));
    let index = object_key(id, 10);
    let mut duplicate = 1_u64.to_be_bytes().to_vec();
    duplicate.extend([2]);
    duplicate.extend(LAST_INDEX.iter().flat_map(|unit| unit.to_be_bytes()));
    let malformed_key = PointKey {
        key: [source.key.as_slice(), &[0]].concat(),
        ..source.clone()
    };
    let other_space = PointKey {
        space: Space::Root,
        ..source.clone()
    };
    for change in [
        Change::Put(header, vec![1; 15]),
        Change::Put(source.clone(), vec![0, b'(']),
        Change::Put(source, vec![0; 131_073]),
        Change::Put(last_index, vec![0x0a, 7, 0]),
        Change::Put(enumerable, vec![1]),
        Change::Delete(position),
        Change::Delete(slot(id, 0)),
        Change::Put(slot(id, 1), duplicate),
        Change::Put(index, vec![0; 16]),
        Change::Delete(object_key(id, 1)),
        Change::Put(malformed_key, vec![]),
        Change::Put(other_space, vec![]),
        Change::Put(allocation(), 1_u64.to_be_bytes().to_vec()),
        Change::Delete(allocation()),
    ] {
        let mut group = store.begin(Some("base")).unwrap();
        group.stage_group(&[change]).unwrap();
        assert_rejected(commit(group, "forged"));
        assert_eq!(store.snapshot().unwrap().unwrap().revision, "base");
    }
    SqliteStore::open(fixture.db()).unwrap();
}

#[test]
fn rolling_back_a_savepoint_discards_dirty_owners_and_the_frontier_worklist() {
    let (fixture, id) = fixture(0);
    let store = SqliteStore::open(fixture.db()).unwrap();
    let mut group = store.begin(Some("base")).unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(
            &[
                Change::Put(companion(regexp::SOURCE_PREFIX, id), vec![0, b'(']),
                Change::Delete(allocation()),
            ],
            &[],
        )
        .unwrap();
    group.discard_delivery().unwrap();
    assert!(matches!(
        commit(group, "rollback"),
        Publication::Committed(_)
    ));
    let reopened = SqliteStore::open(fixture.db()).unwrap();
    assert_eq!(reopened.snapshot().unwrap().unwrap().revision, "rollback");
}

#[test]
fn frontier_changes_are_checked_even_with_no_regexp_objects() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.db()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.enable_regexp_format().unwrap();
    group
        .stage_group(&[Change::Put(allocation(), vec![0; 7])])
        .unwrap();
    assert_rejected(commit(group, "invalid"));
    let mut group = store.begin(None).unwrap();
    group.enable_regexp_format().unwrap();
    group
        .stage_group(&[Change::Put(allocation(), 8_u64.to_be_bytes().to_vec())])
        .unwrap();
    assert!(matches!(
        commit(group, "frontier"),
        Publication::Committed(_)
    ));
    let mut group = store.begin(Some("frontier")).unwrap();
    for value in [25_u64, 7] {
        group
            .stage_group(&[Change::Put(allocation(), value.to_be_bytes().to_vec())])
            .unwrap();
    }
    assert_rejected(commit(group, "backward"));
    SqliteStore::open(fixture.db()).unwrap();
}

#[test]
fn deleting_a_complete_unreferenced_instance_preserves_the_validation_proof() {
    let (fixture, id) = fixture(0);
    let store = SqliteStore::open(fixture.db()).unwrap();
    let mut group = store.begin(Some("base")).unwrap();
    let delete = [
        object_key(id, 1),
        companion(regexp::HEADER_PREFIX, id),
        companion(regexp::SOURCE_PREFIX, id),
        descriptor(id, 2, None),
        descriptor(id, 22, None),
        descriptor(id, 12, Some(2)),
        object_key(id, 10),
        object_key(id, 7),
        slot(id, 0),
    ]
    .map(Change::Delete);
    group.stage_group(&delete).unwrap();
    assert!(matches!(
        commit(group, "removed"),
        Publication::Committed(_)
    ));
    SqliteStore::open(fixture.db()).unwrap();
}

#[test]
fn out_of_band_edits_invalidate_existing_handles_and_cold_open() {
    let edits = [
        "UPDATE pigiron_record SET value = X'0028' WHERE space = 1 AND key = ?1",
        "UPDATE pigiron_record SET space = 0 WHERE space = 1 AND key = ?1",
        "UPDATE pigiron_record SET key = CAST(key || X'00' AS BLOB) WHERE space = 1 AND key = ?1",
        "UPDATE pigiron_record SET key = X'ff' WHERE space = 1 AND key = ?1",
        "DELETE FROM pigiron_record WHERE space = 1 AND key = ?1",
        // Restore the original bytes. The direct SQL transaction has no proof for
        // this edit, even when it leaves a semantically valid snapshot.
        "UPDATE pigiron_record SET value = value WHERE space = 1 AND key = ?1",
    ];
    for sql in edits {
        let (fixture, id) = fixture(0);
        let store = SqliteStore::open(fixture.db()).unwrap();
        let raw = Connection::open(fixture.db()).unwrap();
        raw.execute(sql, [companion(regexp::SOURCE_PREFIX, id).key])
            .unwrap();
        let error = store
            .begin(Some("base"))
            .err()
            .expect("dirty head accepted");
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(store.snapshot().unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_corrupt_open(&fixture);
    }
    for sql in [
        "UPDATE pigiron_meta SET version = '42'",
        "UPDATE pigiron_meta SET revision = 'other'",
        "DROP TRIGGER pigiron_regexp_update",
        "DELETE FROM pigiron_regexp_dirty",
    ] {
        let (fixture, _) = fixture(0);
        Connection::open(fixture.db())
            .unwrap()
            .execute(sql, [])
            .unwrap();
        assert_corrupt_open(&fixture);
    }
    {
        let (fixture, _) = fixture(0);
        let raw = Connection::open(fixture.db()).unwrap();
        raw.execute("INSERT INTO pigiron_record VALUES (0, X'ff', X'0061')", [])
            .unwrap();
        SqliteStore::open(fixture.db()).unwrap();
        raw.execute(
            "UPDATE pigiron_record SET space = 1, key = ?1 WHERE space = 0 AND key = X'ff'",
            [companion(
                regexp::SOURCE_PREFIX,
                ObjectId::from_bytes(2_u64.to_be_bytes()),
            )
            .key],
        )
        .unwrap();
        assert_corrupt_open(&fixture);
    }
    let (fixture, id) = fixture(0);
    let raw = Connection::open(fixture.db()).unwrap();
    raw.execute(
        "INSERT OR REPLACE INTO pigiron_record VALUES (1, ?1, ?2)",
        params![object_key(id, 1).key, [1u8]],
    )
    .unwrap();
    assert_corrupt_open(&fixture);
}

fn assert_corrupt_open(fixture: &Fixture) {
    let error = SqliteStore::open(fixture.db())
        .err()
        .expect("invalid SQLite checkpoint reopened");
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
}

#[cfg(feature = "checkpoint-transfer")]
#[test]
fn native_typed_import_requires_full_validation_before_sealing_the_proof() {
    use crate::vm::{initialize_consumer_for_profile, Lineage};

    let source = Fixture::new();
    let destination = Fixture::new();
    let source_store = SqliteStore::open(source.db()).unwrap();
    let destination_store = SqliteStore::open(destination.db()).unwrap();
    let lineage = "2b".repeat(32);
    let mut group = source_store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, Lineage::new([43; 32]), ScriptProfile::RegExp43)
        .unwrap();
    let id = generate(&mut group, 0);
    assert!(matches!(commit(group, "image"), Publication::Committed(_)));

    let image = source_store.export_transfer(&lineage).unwrap();
    let mut forged = source_store.export_transfer(&lineage).unwrap();
    forged
        .points
        .insert(companion(regexp::SOURCE_PREFIX, id), vec![0, b'(']);
    assert_eq!(
        destination_store
            .import_transfer(&forged, &lineage)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    assert!(destination_store.snapshot().unwrap().is_none());

    destination_store.import_transfer(&image, &lineage).unwrap();
    let reopened = SqliteStore::open(destination.db()).unwrap();
    assert_eq!(reopened.snapshot().unwrap().unwrap().revision, "image");
    assert_eq!(reopened.export_transfer(&lineage).unwrap(), image);
}

#[test]
fn lookahead_publication_and_cold_proof_follow_the_exact_version() {
    let pattern = "(?=a)".encode_utf16().collect::<Vec<_>>();
    for profile in [ScriptProfile::RegExp43, ScriptProfile::RegExpLookahead44] {
        let fixture = Fixture::new();
        let store = SqliteStore::open(fixture.db()).unwrap();
        let mut group = store.begin(None).unwrap();
        select_profile(&mut group, profile);
        let id = generate_with_pattern(&mut group, 0, &pattern, b"ig");
        let published = commit(group, "pattern");
        if profile == ScriptProfile::RegExp43 {
            assert_rejected(published);
            assert!(store.snapshot().unwrap().is_none());
            continue;
        }
        assert!(matches!(published, Publication::Committed(_)));
        assert_eq!(
            SqliteStore::open(fixture.db())
                .unwrap()
                .snapshot()
                .unwrap()
                .unwrap()
                .format_version,
            "44"
        );
        Connection::open(fixture.db())
            .unwrap()
            .execute(
                "UPDATE pigiron_record SET value = value WHERE space = 1 AND key = ?1",
                [companion(regexp::SOURCE_PREFIX, id).key],
            )
            .unwrap();
        assert_corrupt_open(&fixture);
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn import_checks_the_pattern_against_the_checkpoint_tuple() {
    use crate::store::transfer::LogicalCheckpoint;
    use crate::vm::{initialize_consumer_for_profile, Lineage};
    let lineage = "2b".repeat(32);
    let lookahead = "(?=a)"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    for profile in [ScriptProfile::RegExp43, ScriptProfile::RegExpLookahead44] {
        let source = Fixture::new();
        let destination = Fixture::new();
        let store = SqliteStore::open(source.db()).unwrap();
        let mut group = store.begin(None).unwrap();
        initialize_consumer_for_profile(&mut group, Lineage::new([43; 32]), profile).unwrap();
        let id = generate_with_pattern(&mut group, 0, &[0x61; 5], b"ig");
        assert!(matches!(
            commit(group, "original"),
            Publication::Committed(_)
        ));
        let mut image = store.export_transfer(&lineage).unwrap();
        image
            .points
            .insert(companion(regexp::SOURCE_PREFIX, id), lookahead.clone());
        let imported = SqliteStore::open(destination.db()).unwrap();
        let decoded = LogicalCheckpoint::from_json(&image.to_json(), &lineage);
        let publication = imported.import_transfer(&image, &lineage);
        if profile == ScriptProfile::RegExp43 {
            assert_eq!(decoded.err().unwrap().kind, StoreErrorKind::Corrupt);
            assert_eq!(publication.unwrap_err().kind, StoreErrorKind::Corrupt);
            assert!(imported.snapshot().unwrap().is_none());
        } else {
            assert_eq!(decoded.unwrap().to_json(), image.to_json());
            publication.unwrap();
            assert_eq!(
                imported.export_transfer(&lineage).unwrap().to_json(),
                image.to_json()
            );
        }
    }
}
