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
    let changes = [Change::Put(ordinal.clone(), 1u64.to_be_bytes().to_vec())];
    let mut first = CleanupIndex::prepare(&mut a, &changes).unwrap();
    let mut second = CleanupIndex::prepare(&mut b, &changes).unwrap();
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
