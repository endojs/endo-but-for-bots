mod late_install;

use super::*;
use crate::{
    sqlite::{layout_tests::Fixture, NextHead, Publication, SqliteStore},
    store::finalization_eligibility::collection_key,
    vm::create_finalization_cells_compartment,
};

#[test]
fn a_disposable_cleanup_writer_cannot_publish_or_cross_writer_bindings() {
    let left = Fixture::new();
    let right = Fixture::new();
    let left_store = SqliteStore::open_finalization_cells(left.database()).unwrap();
    let right_store = SqliteStore::open_finalization_cells(right.database()).unwrap();

    let head = |revision: &str| NextHead {
        revision: revision.into(),
        format_version: FINALIZATION_CELLS_FORMAT.into(),
        consumer: Vec::new(),
    };
    for store in [&left_store, &right_store] {
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        assert!(matches!(
            group.commit(head("base"), &[]),
            Publication::Committed(_)
        ));
    }
    let mut a = left_store.begin(Some("base")).unwrap();
    let mut b = right_store.begin(Some("base")).unwrap();
    let ordinal = collection_key();
    let mut first = CleanupIndex::bind(&mut a).unwrap();
    let mut second = CleanupIndex::bind(&mut b).unwrap();
    assert!(matches!(
        first.collect(&mut a, CollectionInput, u64::MAX).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        second.collect(&mut b, CollectionInput, u64::MAX).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert_eq!(first.collection(&mut a).unwrap(), Some(NonZeroU64::MIN));
    assert_eq!(
        first.collection(&mut b).unwrap_err().kind,
        StoreErrorKind::Stale
    );
    assert_eq!(second.collection(&mut b).unwrap(), Some(NonZeroU64::MIN));
    assert_eq!(
        b.read(std::slice::from_ref(&ordinal)).unwrap(),
        [Some(1u64.to_be_bytes().to_vec())]
    );

    assert!(matches!(
        a.commit(head("cannot-publish"), &[]),
        Publication::Failed(error) if error.kind == StoreErrorKind::UnsupportedFormat
    ));
    b.discard().unwrap();
    drop(left_store);
    let reopened = SqliteStore::open_finalization_cells(left.database()).unwrap();
    let mut original = reopened.begin(Some("base")).unwrap();
    assert_eq!(original.read(&[ordinal]).unwrap(), [None]);
    let history_tables: u64 = original
        .connection
        .as_ref()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name LIKE 'pigiron_gc_%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(history_tables, 0);
    original.discard().unwrap();
}

#[test]
fn empty_collection_seals_one_delivery_and_short_fuel_leaves_the_writer_unchanged() {
    use crate::store::finalization_inventory::CollectionMeasurement;

    let fixture = Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let mut index = CleanupIndex::bind(&mut group).unwrap();
    assert_eq!(index.collection(&mut group).unwrap(), None);
    let CollectionMeasurement::Complete { fuel } = group
        .finalization_inventory()
        .unwrap()
        .measure_collection(u64::MAX)
        .unwrap()
    else {
        panic!("empty fixture collection must complete");
    };

    assert!(matches!(
        index
            .collect(&mut group, CollectionInput, fuel.consumed - 1)
            .unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    let ordinal = collection_key();
    assert_eq!(index.collection(&mut group).unwrap(), None);
    assert_eq!(group.read(std::slice::from_ref(&ordinal)).unwrap(), [None]);
    assert_eq!(CleanupIndex::completed(&group), 0);

    let DeliveryProgress::Quiescent { fuel: installed } = index
        .collect(&mut group, CollectionInput, fuel.consumed)
        .unwrap()
    else {
        panic!("exactly funded collection must seal");
    };
    assert_eq!(installed.remaining, 0);
    assert_eq!(installed.consumed, fuel.consumed);
    assert_eq!(index.collection(&mut group).unwrap(), Some(NonZeroU64::MIN));
    assert_eq!(
        group.read(std::slice::from_ref(&ordinal)).unwrap(),
        [Some(1u64.to_be_bytes().to_vec())]
    );
    assert_eq!(CleanupIndex::completed(&group), 1);
    assert!(CleanupIndex::outputs(&mut group).unwrap().is_empty());

    assert!(matches!(
        index.collect(&mut group, CollectionInput, 0).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert_eq!(index.collection(&mut group).unwrap(), Some(NonZeroU64::MIN));
    assert_eq!(CleanupIndex::completed(&group), 1);
    assert!(matches!(
        index
            .collect(&mut group, CollectionInput, u64::MAX)
            .unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert_eq!(index.collection(&mut group).unwrap(), NonZeroU64::new(2));
    assert_eq!(
        group.read(&[ordinal]).unwrap(),
        [Some(2u64.to_be_bytes().to_vec())]
    );
    assert_eq!(CleanupIndex::completed(&group), 2);
    group.discard().unwrap();
}

#[test]
fn failed_point_stage_rolls_back_the_clock_and_preserves_earlier_deliveries() {
    let fixture = Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let mut index = CleanupIndex::bind(&mut group).unwrap();
    assert!(matches!(
        index
            .collect(&mut group, CollectionInput, u64::MAX)
            .unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));

    group.begin_delivery().unwrap();
    let output = Output {
        tag: 42,
        payload: vec![7],
    };
    group.stage(&[], std::slice::from_ref(&output)).unwrap();
    group.finish_delivery().unwrap();
    let before = CleanupIndex::completed(&group);
    let ordinal = collection_key();
    group
        .connection
        .as_ref()
        .unwrap()
        .execute_batch(
            "CREATE TEMP TRIGGER reject_collection_point BEFORE INSERT ON main.pigiron_record
         WHEN NEW.space = 4 AND NEW.key = CAST('finalization-collection' AS BLOB)
            AND EXISTS (SELECT 1 FROM pigiron_gc_clock WHERE last = x'0000000000000002')
         BEGIN SELECT RAISE(ABORT, 'collection point after history update'); END;",
        )
        .unwrap();

    let error = index
        .collect(&mut group, CollectionInput, u64::MAX)
        .unwrap_err();
    assert!(
        error
            .diagnostic
            .contains("collection point after history update"),
        "{error}"
    );
    assert_eq!(index.collection(&mut group).unwrap(), Some(NonZeroU64::MIN));
    assert_eq!(
        group.read(std::slice::from_ref(&ordinal)).unwrap(),
        [Some(1u64.to_be_bytes().to_vec())]
    );
    assert_eq!(CleanupIndex::completed(&group), before);
    assert_eq!(CleanupIndex::outputs(&mut group).unwrap(), [output.clone()]);

    group
        .connection
        .as_ref()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_collection_point")
        .unwrap();
    assert!(matches!(
        index
            .collect(&mut group, CollectionInput, u64::MAX)
            .unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert_eq!(index.collection(&mut group).unwrap(), NonZeroU64::new(2));
    assert_eq!(
        group.read(&[ordinal]).unwrap(),
        [Some(2u64.to_be_bytes().to_vec())]
    );
    assert_eq!(CleanupIndex::completed(&group), before + 1);
    assert_eq!(CleanupIndex::outputs(&mut group).unwrap(), [output]);
    group.discard().unwrap();
}
