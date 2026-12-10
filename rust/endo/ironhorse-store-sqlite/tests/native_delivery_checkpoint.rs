use ironhorse_store_sqlite::SqliteHeapStore;
use std::process::Command;

#[path = "../../../engine/ironhorse-snapshot/tests/native_delivery_checkpoint/checks.rs"]
mod checks;
mod common;

const REOPEN_PATH: &str = "IRONHORSE_NATIVE_DELIVERY_CHECKPOINT_PATH";

#[test]
fn failed_delivery_requires_checkpoint_restore() {
    if ironhorse_vm::MATH_PROVIDER == "platform" {
        return; // Native delivery requires the consensus math provider.
    }
    if let Some(path) = std::env::var_os(REOPEN_PATH) {
        let mut store = SqliteHeapStore::open(path).unwrap();
        checks::restore_and_continue(&mut store);
        return;
    }
    let dir = common::TempDir::new("ironhorse-native-delivery-checkpoint");
    let path = dir.join("checkpoint.sqlite");
    {
        let mut store = SqliteHeapStore::open(&path).unwrap();
        checks::seed_and_fail(&mut store);
    }
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "failed_delivery_requires_checkpoint_restore"])
        .env(REOPEN_PATH, &path)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "ordinary SQLite reopen failed: {}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
