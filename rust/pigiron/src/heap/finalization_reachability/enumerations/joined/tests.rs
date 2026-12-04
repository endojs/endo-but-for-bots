use super::*;
use crate::{
    heap::for_in::{execution_key, SEEN, SNAPSHOT},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

fn verify_all(image: &Image) -> Result<usize, StoreError> {
    let mut after = None;
    let mut cursors = 0;
    while let Some(key) = image.next_key(after) {
        if let Joined::Cursor { id, object } = image.verify(key)? {
            assert_eq!(key, Key::Cursor(id));
            assert!(matches!(object, Value::Object(_)));
            cursors += 1;
        }
        after = Some(key);
    }
    Ok(cursors)
}

#[test]
fn guest_for_in_joins_all_suspension_kinds_and_rejects_corrupt_companions() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
    let script = r#"
        const object = { first: 1, second: 2 };
        const pending = new Promise(() => {});
        async function ordinary() { for (const name in object) await pending; }
        function* sync() { for (const name in object) yield name; }
        async function* asyncGen() { for (const name in object) yield await pending; }
        ordinary();
        sync().next();
        asyncGen().next();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let result = run_delivery(&mut group, 0, script, 400_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );

    let source = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut points = Vec::new();
    let mut after = None;
    loop {
        match source.next_point(after.as_ref(), budget).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                points.push((cursor.key().clone(), value));
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }

    let mut intact = Image::default();
    for (key, record) in &points {
        intact.observe(key, record).unwrap();
    }
    assert_eq!(verify_all(&intact).unwrap(), 3);
    assert_eq!(intact.frame_bytes.len(), 3);

    for remove in [
        b"script-for-in-seen/".as_slice(),
        b"script-for-in-snapshot/",
        b"script-async-for-in/",
    ] {
        let mut incomplete = Image::default();
        let mut removed = false;
        for (key, record) in &points {
            if !removed && key.space == Space::Execution && key.key.starts_with(remove) {
                removed = true;
                continue;
            }
            incomplete.observe(key, record).unwrap();
        }
        assert!(removed);
        assert!(verify_all(&incomplete).is_err());
    }

    let mut wrong_membership = Image::default();
    for (key, record) in &points {
        let (key, record) =
            if let Some(Role::Seen { id, index, .. }) = decode_point(key, record).unwrap() {
                (
                    execution_key(SEEN, id, &[5, 0, b'x']),
                    index.to_be_bytes().to_vec(),
                )
            } else {
                (key.clone(), record.clone())
            };
        wrong_membership.observe(&key, &record).unwrap();
    }
    assert!(verify_all(&wrong_membership).is_err());
}

#[test]
fn malformed_keys_and_scalar_encodings_are_refused() {
    let name = [5, 0xd8, 0];
    let mut level_and_index = [0; 8];
    let point = |suffix: &[u8]| execution_key(SNAPSHOT, 1, suffix);
    assert!(decode_point(&point(&level_and_index), &name).is_err());
    level_and_index[3] = 1;
    assert!(matches!(
        decode_point(&point(&level_and_index), &name),
        Ok(Some(Role::Snapshot { .. }))
    ));
    assert!(decode_point(&point(&level_and_index), &[5, 0]).is_err());
    level_and_index[4..].copy_from_slice(&super::super::MAX_KEYS.to_be_bytes());
    assert!(decode_point(&point(&level_and_index), &name).is_err());
    assert!(decode_point(&execution_key(SEEN, 0, &name), &0u32.to_be_bytes()).is_err());
}
