use super::*;
use crate::{
    heap::{encode_value, promise::MAX_VALUE_BYTES, Value},
    store::{Change, PointKey, Space, StoreErrorKind},
};

fn stage_wide_root(group: &mut impl StoreGroup, value: &[u8]) -> PointKey {
    seed(group);
    // Sort before the fixture's other roots so the first payload debit is known.
    let mut key = b"heap:\0".to_vec();
    key.extend([b'x'; 4096]);
    let point = PointKey {
        space: Space::Root,
        key,
    };
    group
        .stage_group(&[Change::Put(point.clone(), value.to_vec())])
        .unwrap();
    point
}

fn check_payload_boundary(source: &impl InventoryReader, key: &PointKey, width: u64) {
    let initial_grant = directory_budget(0, 0).unwrap().logical_bytes + 1;
    assert!(key.key.len() as u64 > initial_grant);
    assert!(width > initial_grant);
    let read = source.next_point(None, directory_budget(8192, width).unwrap());
    let InventoryResult::Point { cursor, value } = read.outcome.unwrap() else {
        panic!("expected the wide root to be the first inventory point");
    };
    assert_eq!(cursor.key(), key);
    assert_eq!(value.len() as u64, width);

    // Input start and the inventory successor each cost one. A refused payload
    // leaves those debits intact, and a paid payload can still fail installation.
    exhausted(
        measure(source, None, 1 + width, |_, _| {}).unwrap(),
        1 + width,
        2,
    );
    exhausted(
        measure(source, None, 2 + width, |_, _| {}).unwrap(),
        2 + width,
        2 + width,
    );
}

fn check_valid_root(
    source: &impl InventoryReader,
    key: &PointKey,
    width: u64,
) -> (Vec<(ProjectionProgress, u64)>, u64) {
    check_payload_boundary(source, key, width);
    let (steps, exact) = transcript(source);
    exhausted(
        measure(source, None, exact - 1, |_, _| {}).unwrap(),
        exact - 1,
        exact - 1,
    );
    assert!(matches!(
        measure(source, None, exact, |_, _| {}).unwrap(),
        CollectionMeasurement::Complete { fuel } if fuel.consumed == exact && fuel.remaining == 0
    ));
    (steps, exact)
}

#[test]
fn wide_inventory_point_preserves_exact_fuel_and_refused_debits() {
    let value = encode_value(&Value::String(vec![u16::from(b'x'); 2048]));
    let width = value.len() as u64;
    let memory = MemoryStore::new();
    let mut group = memory.begin(None).unwrap();
    let key = stage_wide_root(&mut group, &value);
    let source = group.finalization_inventory().unwrap();
    let expected = check_valid_root(&source, &key, width);
    assert_eq!(expected.0[1], (ProjectionProgress::Inventory, 3 + width));

    #[cfg(feature = "native-sqlite")]
    {
        use crate::sqlite::{layout_tests::Fixture, SqliteStore};
        let fixture = Fixture::new();
        let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let mut group = store.begin(None).unwrap();
        let key = stage_wide_root(&mut group, &value);
        let source = group.finalization_inventory().unwrap();
        assert_eq!(check_valid_root(&source, &key, width), expected);
    }
}

fn check_malformed_root(source: &impl InventoryReader, key: &PointKey, width: u64) {
    check_payload_boundary(source, key, width);
    let error = measure(source, None, 3 + width, |_, _| {}).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert_eq!(error.diagnostic, "named root exceeds Value bounds");
}

#[test]
fn wide_malformed_inventory_point_retains_payload_and_validation_order() {
    let value = vec![0; MAX_VALUE_BYTES + 1];
    let width = value.len() as u64;
    let memory = MemoryStore::new();
    let mut group = memory.begin(None).unwrap();
    let key = stage_wide_root(&mut group, &value);
    let source = group.finalization_inventory().unwrap();
    check_malformed_root(&source, &key, width);

    #[cfg(feature = "native-sqlite")]
    {
        use crate::sqlite::{layout_tests::Fixture, SqliteStore};
        let fixture = Fixture::new();
        let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let mut group = store.begin(None).unwrap();
        let key = stage_wide_root(&mut group, &value);
        let source = group.finalization_inventory().unwrap();
        check_malformed_root(&source, &key, width);
    }
}
