//! Current conversion fence for an authentic ordinary v38 Map checkpoint.
//! The historical workflow runs the M4T1 conversion controls on the v38 engine.

#![forbid(unsafe_code)]

mod common;

use std::fs;

use ironhorse_snapshot::{HeapStore, Signature, StoreError};
use ironhorse_store_sqlite::SqliteHeapStore;

#[test]
fn historical_ordinary_checkpoint_requires_migration_before_m4t1_conversion() {
    let dir = common::TempDir::new("m4-v38-conversion-fence");
    let path = dir.join("ordinary.sqlite");
    let fixture = include_bytes!("fixtures/m4t1-v38/ordinary.sqlite");
    fs::write(&path, fixture).unwrap();

    let signature = Signature::new("m4-fixture-source");
    let mut store = SqliteHeapStore::open(&path).unwrap();
    let predecessor = store.manifest().unwrap();
    assert_eq!(predecessor.store_schema, 38);
    assert_eq!(predecessor.signature, signature);
    assert_eq!(
        store.convert_trial_maps(&signature),
        Err(StoreError::NeedsMigration { found: 38 })
    );
    assert_eq!(store.manifest().unwrap(), predecessor);
    store.close().unwrap();
    assert!(fs::read(&path).unwrap() == fixture.as_slice());
}
