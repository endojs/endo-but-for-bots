use super::*;
use crate::store::{Change, MemoryStore, Space, Store, StoreGroup};

fn point(space: Space, bytes: Vec<u8>) -> PointKey {
    PointKey { space, key: bytes }
}

fn mask(depth: u8, prefix: u64) -> PointKey {
    point(
        Space::Heap,
        [
            &[0x1a][..],
            &1u64.to_be_bytes(),
            &7u64.to_be_bytes(),
            &[depth],
            &prefix.to_be_bytes(),
        ]
        .concat(),
    )
}

fn seed(group: &mut impl StoreGroup, key: &PointKey, value: &[u8]) {
    group.enable_finalization_cells_format().unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Put(key.clone(), value.to_vec())], &[])
        .unwrap();
    group.finish_delivery().unwrap();
}

fn check(source: impl InventoryReader, key: &PointKey, value: &[u8]) {
    let grant = directory_budget(256, 1 << 20).unwrap();
    let width = value.len() as u64;

    for (initial, remains) in [(0, 0), (width, width - 1), (width + 1, 0)] {
        let mut directory = source.open_directory().unwrap();
        let fuel = Fuel::new(initial);
        directory.set_fuel(fuel.clone());
        assert!(directory.advance(grant).outcome.is_err());
        assert_eq!(fuel.remaining(), remains);
        assert!(fuel.exhausted());
        assert!(directory.after.is_none());
    }

    let mut directory = source.open_directory().unwrap();
    let fuel = Fuel::new(width + 3);
    directory.set_fuel(fuel.clone());
    assert_eq!(
        directory.advance(grant).outcome.unwrap(),
        DirectoryProgress::Point {
            key: key.clone(),
            value: value.to_vec()
        }
    );
    assert_eq!(fuel.remaining(), 1);
    assert_eq!(
        directory.advance(grant).outcome.unwrap(),
        DirectoryProgress::Exhausted
    );
    assert_eq!(fuel.remaining(), 0);
    assert!(!fuel.exhausted());

    let length_only = Fuel::new(1);
    directory.set_fuel(length_only.clone());
    assert_eq!(
        directory.lookup(key, 0, grant).outcome.unwrap(),
        LookupProgress::TooWide { value_bytes: width }
    );
    assert_eq!(length_only.remaining(), 0);
    assert!(!length_only.exhausted());

    let short = Fuel::new(width);
    directory.set_fuel(short.clone());
    assert!(directory.lookup(key, width, grant).outcome.is_err());
    assert_eq!(short.remaining(), width - 1);
    assert!(short.exhausted());

    let exact = Fuel::new(width + 1);
    directory.set_fuel(exact.clone());
    assert_eq!(
        directory.lookup(key, width, grant).outcome.unwrap(),
        LookupProgress::Point(value.to_vec())
    );
    assert_eq!(exact.remaining(), 0);
    assert!(!exact.exhausted());
}

fn check_deferrals(source: impl InventoryReader, key: &PointKey, value: &[u8]) {
    let grant = directory_budget(256, 1 << 20).unwrap();
    let hit = DirectoryProgress::Point {
        key: key.clone(),
        value: value.to_vec(),
    };
    let mut baseline = source.open_directory().unwrap();
    let first = baseline.advance(grant);
    assert_eq!(first.outcome.unwrap(), hit);
    let last = baseline.advance(grant);
    assert_eq!(last.outcome.unwrap(), DirectoryProgress::Exhausted);

    // Keep the full source byte allowance and leave one operation short
    // of installing the locator or completing the terminal cursor CAS.
    let one_short = |work: Work| Budget {
        record_operations: work.record_operations - 1,
        logical_bytes: grant.logical_bytes,
    };
    let width = value.len() as u64;
    for initial in [width + 2, width + 3] {
        let mut single = source.open_directory().unwrap();
        let single_fuel = Fuel::new(initial);
        single.set_fuel(single_fuel.clone());
        assert_eq!(single.advance(grant).outcome.unwrap(), hit);
        assert_eq!(single_fuel.remaining(), initial - width - 2);
        let end = single.advance(grant).outcome;
        if initial == width + 2 {
            assert!(end.is_err());
            assert!(single_fuel.exhausted());
        } else {
            assert_eq!(end, Ok(DirectoryProgress::Exhausted));
            assert!(!single_fuel.exhausted());
        }
        assert_eq!(single_fuel.remaining(), 0);

        let mut sliced = source.open_directory().unwrap();
        let fuel = Fuel::new(initial);
        sliced.set_fuel(fuel.clone());
        let deferred_hit = sliced.advance(one_short(first.work));
        assert_eq!(deferred_hit.outcome.unwrap(), DirectoryProgress::Deferred);
        assert!(deferred_hit.work.record_operations > 1);
        assert!(sliced.after.is_none());
        assert_eq!(fuel.remaining(), initial);
        assert!(!fuel.exhausted());

        assert_eq!(sliced.advance(grant).outcome.unwrap(), hit);
        assert_eq!(fuel.remaining(), initial - width - 2);
        if initial > width + 2 {
            let deferred_miss = sliced.advance(one_short(last.work));
            assert_eq!(deferred_miss.outcome.unwrap(), DirectoryProgress::Deferred);
            assert!(deferred_miss.work.record_operations > 1);
            assert!(!sliced.complete);
            assert_eq!(fuel.remaining(), 1);
            assert!(!fuel.exhausted());
        }

        assert_eq!(sliced.advance(grant).outcome, end);
        assert_eq!(fuel.remaining(), single_fuel.remaining());
        assert_eq!(fuel.exhausted(), single_fuel.exhausted());
    }

    let lookup = baseline.lookup(key, width, grant);
    assert_eq!(
        lookup.outcome.unwrap(),
        LookupProgress::Point(value.to_vec())
    );
    let fuel = Fuel::new(width + 1);
    baseline.set_fuel(fuel.clone());
    let short_lookup = Budget {
        record_operations: grant.record_operations,
        logical_bytes: lookup.work.logical_bytes - 1,
    };
    assert_eq!(
        baseline.lookup(key, width, short_lookup).outcome.unwrap(),
        LookupProgress::Deferred
    );
    assert_eq!(fuel.remaining(), width + 1);
    assert!(!fuel.exhausted());
    assert_eq!(
        baseline.lookup(key, width, grant).outcome.unwrap(),
        LookupProgress::Point(value.to_vec())
    );
    assert_eq!(fuel.remaining(), 0);
    assert!(!fuel.exhausted());
}

#[test]
fn direct_and_deferred_debits_agree_for_plain_and_packed_logical_values() {
    for (key, value) in [
        (point(Space::Heap, [0x21; 17].to_vec()), vec![8; 4096]),
        (mask(1, 1), vec![0, 1]),
        (mask(2, 0x19), vec![1, 2, 3]),
    ] {
        let memory = MemoryStore::new();
        let mut memory = memory.begin(None).unwrap();
        seed(&mut memory, &key, &value);
        check(memory.finalization_inventory().unwrap(), &key, &value);
        check_deferrals(memory.finalization_inventory().unwrap(), &key, &value);
        #[cfg(feature = "native-sqlite")]
        {
            use crate::sqlite::{layout_tests::Fixture, SqliteStore};
            let fixture = Fixture::new();
            let sqlite = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
            let mut sqlite = sqlite.begin(None).unwrap();
            seed(&mut sqlite, &key, &value);
            check(sqlite.finalization_inventory().unwrap(), &key, &value);
            check_deferrals(sqlite.finalization_inventory().unwrap(), &key, &value);
        }
    }
}
