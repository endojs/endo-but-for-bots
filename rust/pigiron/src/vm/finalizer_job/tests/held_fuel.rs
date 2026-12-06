use super::*;
use crate::{
    heap::{finalization_cells as cells, promise::MAX_VALUE_BYTES},
    store::{Change, PointKey, StoreErrorKind},
};

fn first_held(group: &mut MemoryGroup<'_>) -> (u64, PointKey, Vec<u8>) {
    let global = compartment_global(group, COMPARTMENT).unwrap().unwrap();
    let Value::Object(owner) = Heap::new(group)
        .get_property(global, &[u16::from(b'a')])
        .unwrap()
    else {
        panic!("missing first registry");
    };
    let held_key = cells::held_key(owner, NonZeroU64::MIN);
    let state = group
        .read_bounded(&cells::owner_state_key(owner), cells::MAX_OWNER_STATE_BYTES)
        .unwrap()
        .unwrap();
    let held = group
        .read_bounded(&held_key, MAX_VALUE_BYTES)
        .unwrap()
        .unwrap();
    let (_, callback) = cells::decode_owner_state(&state).unwrap();
    // Input, vat seek, callback framing, owner seek, and held framing.
    let framed = 5 + u64::try_from(callback.len()).unwrap();
    (framed, held_key, held)
}

#[test]
fn held_width_refusal_leaves_the_cell_available_to_retry() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let mut index = seed(&mut group);
    let (framed, key, bytes) = first_held(&mut group);
    let width = u64::try_from(bytes.len()).unwrap();

    let result = cleanup(&mut group, &mut index, 1, framed + width - 1);
    assert!(matches!(result, DeliveryProgress::FuelExhausted { fuel }
        if fuel.consumed == framed && fuel.remaining == width - 1));
    let result = cleanup(&mut group, &mut index, 1, framed + width);
    assert!(matches!(result, DeliveryProgress::FuelExhausted { fuel }
        if fuel.consumed == framed + width && fuel.remaining == 0));
    assert_eq!(group.read(&[key]).unwrap(), [Some(bytes)]);
    guest_state(&mut group, "start;", 0);
    quiescent(cleanup(&mut group, &mut index, 1, BUDGET));
    guest_state(&mut group, "start;A1;pA1;", 2);
    group.discard().unwrap();
}

#[test]
fn held_probe_and_payload_validation_follow_their_respective_debits() {
    let store = MemoryStore::new();
    for missing in [true, false] {
        let mut group = store.begin(None).unwrap();
        let mut index = seed(&mut group);
        let (framed, key, bytes) = first_held(&mut group);
        let width = u64::try_from(bytes.len()).unwrap();
        let (change, required, consumed) = if missing {
            (Change::Delete(key), framed, framed - 1)
        } else {
            // Keep the length valid but supply an invalid Value tag.
            (
                Change::Put(key, vec![0xff; bytes.len()]),
                framed + width,
                framed,
            )
        };
        group.begin_delivery().unwrap();
        group.stage(&[change], &[]).unwrap();
        group.finish_delivery().unwrap();

        let result = cleanup(&mut group, &mut index, 1, required - 1);
        assert!(matches!(result, DeliveryProgress::FuelExhausted { fuel }
            if fuel.consumed == consumed && fuel.remaining == required - 1 - consumed));
        let error = run(&mut group, &mut index, NonZeroU64::MIN, required).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
    }
}
