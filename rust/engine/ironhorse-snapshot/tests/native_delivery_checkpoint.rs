#[path = "native_delivery_checkpoint/checks.rs"]
mod checks;

#[test]
fn failed_delivery_requires_checkpoint_restore() {
    if ironhorse_vm::MATH_PROVIDER == "platform" {
        return; // Native delivery requires the consensus math provider.
    }
    let mut store = ironhorse_snapshot::store::MemoryStore::new();
    checks::seed_and_fail(&mut store);
    checks::restore_and_continue(&mut store);
}
