//! Physical layout qualification before guest profile admission.
use super::*;
use crate::store::finalization_eligibility::{
    collection_key,
    records::{owner_record, vat_record},
    Cell, Order,
};
use core::num::NonZeroU64;

fn open(path: &Path) -> Result<SqliteStore, StoreError> {
    SqliteStore::open_layout(path, Some(FINALIZATION_CLEANUP_LAYOUT))
}

#[test]
fn layout_six_is_explicit_and_cannot_convert_an_earlier_lineage() {
    let fresh = layout_tests::Fixture::new();
    let path = fresh.database();
    let store = open(&path).unwrap();
    assert_eq!(physical_version(&store.reader).unwrap(), 6);
    assert!(store.snapshot().unwrap().is_none());
    assert!(store.layout.check_profile("69").is_ok());
    assert!(store.layout.check_profile("68").is_err());
    drop(store);
    assert!(SqliteStore::open(&path).is_err());
    assert!(SqliteStore::open_finalization_cells(&path).is_err());
    assert!(open(&path).unwrap().snapshot().unwrap().is_none());

    let prior = layout_tests::Fixture::new();
    let path = prior.database();
    let old = SqliteStore::open_finalization_cells(&path).unwrap();
    assert!(old.layout.check_profile("69").is_err());
    assert!(open(&path).is_err());
    assert_eq!(physical_version(&old.reader).unwrap(), 5);
    assert!(old.snapshot().unwrap().is_none());
}

#[test]
fn paired_indexes_use_the_cell_partition_and_rollback_with_history() {
    let fixture = layout_tests::Fixture::new();
    let path = fixture.database();
    let store = open(&path).unwrap();
    let cell = Cell {
        owner: NonZeroU64::new(42).unwrap(),
        order: Order {
            clearing_input: NonZeroU64::MIN,
            ordinal: NonZeroU64::MAX,
        },
    };
    let (vat, vat_value) = vat_record(cell);
    let (owner, owner_value) = owner_record(cell);
    let edits = [
        Change::Put(vat.clone(), vat_value.clone()),
        Change::Put(owner.clone(), owner_value.clone()),
        Change::Put(collection_key(), 1u64.to_be_bytes().to_vec()),
    ];
    let mut writer = store.begin(None).unwrap();
    writer.select_format(FINALIZATION_CLEANUP_FORMAT).unwrap();
    writer.begin_delivery().unwrap();
    let db = writer.connection.as_ref().unwrap();
    eligibility_history::apply_collection(db, edits.iter().cloned().map(Ok)).unwrap();
    assert_eq!(eligibility_history::next(db, None).unwrap(), Some(cell));
    for key in [&vat, &owner] {
        assert!(matches!(
            store.layout.table(key),
            PointTable::FinalizationCell
        ));
        assert!(matches!(
            Layout::FinalizationCells.table(key),
            PointTable::Record
        ));
        assert!(db
            .execute(
                PointTable::Record.put(),
                params![key.space as u8, key.key, [1u8]]
            )
            .is_err());
    }
    writer.stage(&edits, &[]).unwrap();
    let keys = [vat, owner];
    assert_eq!(
        writer.read(&keys).unwrap(),
        [Some(vat_value), Some(owner_value)]
    );
    assert!(store.snapshot().unwrap().is_none());
    writer.discard_delivery().unwrap();
    assert_eq!(writer.read(&keys).unwrap(), [None, None]);
    let db = writer.connection.as_ref().unwrap();
    assert_eq!(eligibility_history::next(db, None).unwrap(), None);
    assert_eq!(eligibility_history::collection(db).unwrap(), None);
    assert!(!store.layout.occupied(db).unwrap());

    // Seal privately. A quiescent inventory must see both indexes exactly
    // once and exclude all physical history rows from the logical stream.
    writer.begin_delivery().unwrap();
    let db = writer.connection.as_ref().unwrap();
    eligibility_history::apply_collection(db, edits.iter().cloned().map(Ok)).unwrap();
    writer.stage(&edits, &[]).unwrap();
    writer.finish_delivery().unwrap();
    assert!(writer.finalization_inventory().is_err());
    {
        use crate::store::finalization_inventory::{
            advancing_budget, InventoryProgress, InventoryReader,
        };
        let inventory = writer.registration_inventory().unwrap();
        let grant = advancing_budget(148, 8).unwrap();
        let mut after = None;
        for edit in edits {
            let Change::Put(expected, bytes) = edit else {
                unreachable!()
            };
            let InventoryProgress::Point { key, value } =
                inventory.read_after(after.as_ref(), grant).outcome.unwrap()
            else {
                panic!("missing registration point")
            };
            assert_eq!((key.clone(), value), (expected, bytes));
            after = Some(key);
        }
        assert!(matches!(
            inventory.read_after(after.as_ref(), grant).outcome.unwrap(),
            InventoryProgress::Exhausted
        ));
    }
    writer.discard().unwrap();
    drop(store);
    assert!(open(&path).unwrap().snapshot().unwrap().is_none());
}

#[test]
fn reopen_checks_schema_and_unpublished_history_even_without_logical_points() {
    for sql in [
        "DROP INDEX pigiron_gc_pending_by_owner",
        "INSERT INTO pigiron_gc_clock VALUES (1, x'0000000000000001')",
        "DROP TABLE pigiron_finalization_cell",
    ] {
        let fixture = layout_tests::Fixture::new();
        let path = fixture.database();
        drop(open(&path).unwrap());
        let db = Connection::open(&path).unwrap();
        db.execute_batch(sql).unwrap();
        drop(db);
        assert!(open(&path).is_err(), "{sql}");
    }
}

#[test]
fn durable_trial_reopens_with_the_sealed_regexp_proof() {
    let fixture = layout_tests::Fixture::new();
    let path = fixture.database();
    let store = SqliteStore::open_cleanup_trial(&path).unwrap();
    let mut writer = store.begin(None).unwrap();
    writer.select_cleanup_trial().unwrap();
    CleanupIndex::bind(&mut writer).unwrap();
    assert!(matches!(
        writer.commit(
            NextHead {
                revision: "blocked".into(),
                format_version: FINALIZATION_CLEANUP_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Failed(StoreError {
            kind: StoreErrorKind::UnsupportedFormat,
            ..
        })
    ));
    assert!(store.snapshot().unwrap().is_none());

    let mut writer = store.begin(None).unwrap();
    writer.select_cleanup_trial().unwrap();
    CleanupIndex::bind(&mut writer).unwrap();
    let next = NextHead {
        revision: "trial".into(),
        format_version: FINALIZATION_CLEANUP_FORMAT.into(),
        consumer: b"opaque trial metadata".to_vec(),
    };
    assert!(matches!(
        writer.commit_cleanup_trial(next, &[]),
        Publication::Committed(_)
    ));
    drop(store);

    assert!(SqliteStore::open(&path).is_err());
    assert!(SqliteStore::open_weak_collections(&path).is_err());
    assert!(SqliteStore::open_finalization_cells(&path).is_err());
    let store = SqliteStore::open_cleanup_trial(&path).unwrap();
    assert_eq!(
        store.snapshot().unwrap().unwrap().consumer,
        b"opaque trial metadata"
    );
    let mut writer = store.begin(Some("trial")).unwrap();
    assert_eq!(writer.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
    CleanupIndex::bind(&mut writer).unwrap();
    writer.check_trial_points().unwrap();
    writer.discard().unwrap();
    drop(store);

    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.execute("DELETE FROM pigiron_regexp_dirty WHERE kind = 4", [])
            .unwrap(),
        1
    );
    drop(db);
    let error = SqliteStore::open_cleanup_trial(&path).err().unwrap();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
}
