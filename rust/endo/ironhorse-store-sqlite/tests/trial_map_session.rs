//! Current open fence for an authentic converted M4T1 checkpoint.
//! The historical workflow runs the M4T1 session controls on the v38 engine.

#![forbid(unsafe_code)]

mod common;

use std::fs;

use ironhorse_snapshot::StoreError;
use ironhorse_store_sqlite::SqliteHeapStore;

#[test]
fn historical_m4t1_checkpoint_requires_migration_before_attach() {
    let dir = common::TempDir::new("m4-v38-open-fence");
    let path = dir.join("converted.sqlite");
    let fixture = include_bytes!("fixtures/m4t1-v38/converted.sqlite");
    fs::write(&path, fixture).unwrap();

    assert!(matches!(
        SqliteHeapStore::open_trial_maps(&path),
        Err(StoreError::NeedsMigration { found: 38 })
    ));
    assert!(fs::read(&path).unwrap() == fixture.as_slice());
}
