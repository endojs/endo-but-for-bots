use ironhorse_snapshot::machine::bootstrap_mutable_publication;
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_snapshot::{Signature, SnapshotError};
use ironhorse_vm::trial_map::successor::Base;
use ironhorse_vm::Interp;

#[path = "common/compile.rs"]
mod guest_compile;

#[test]
fn resident_row_read_refuses_an_incorrect_map_header() {
    let profile = [7; 32];
    let signature = Signature::new(format!("IH-M4P-2/{}", "07".repeat(32)));
    let mut interp = Interp::new();
    let (bytes, names) = guest_compile::compile("var m = new Map([[1, 11]]);");
    let code = interp.relink_crank(&bytes, &names).unwrap();
    assert!(interp.run(&code).completed);
    let mut store = MemoryStore::new_mutable_publication();
    bootstrap_mutable_publication(interp, &signature, &mut store, profile, b"").unwrap();

    let epoch = store.manifest().unwrap().epoch;
    let (headers, _) = store.mutable_map_directory().unwrap();
    let mut header = headers[0];
    let base = Base { epoch, header };
    assert!(store.mutable_map_at_or_after(base, 0).unwrap().is_some());
    header.next_ordinal += 1;
    assert!(matches!(
        store.mutable_map_at_or_after(Base { epoch, header }, 0),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "mutable Map base header mismatch"
        )))
    ));
}
