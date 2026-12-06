use super::*;
use crate::store::Space;
use std::num::NonZeroU64;

fn object_id(id: u64) -> ObjectId {
    ObjectId::from_bytes(id.to_be_bytes())
}

fn cell_id(id: u64) -> NonZeroU64 {
    NonZeroU64::new(id).unwrap()
}

// check: FINALIZE68-POINTS-1
#[test]
fn exact_owner_cell_and_companion_wire() {
    let owner = object_id(0x0102_0304_0506_0708);
    let cell = cell_id(0x1112_1314_1516_1718);
    let realm = 0x2122_2324_2526_2728;
    let callback = b"\x07\x11FinalizationRegistry.prototype.register";
    let callback_wire = b"\x01\x21\x22\x23\x24\x25\x26\x27\x28\x00\x00\x00\x29\x07\x11FinalizationRegistry.prototype.register";
    let owner_key = owner_state_key(owner);
    assert_eq!(owner_key.space, Space::Heap);
    assert_eq!(
        owner_key.key.as_slice(),
        b"\x1f\x01\x02\x03\x04\x05\x06\x07\x08"
    );
    assert_eq!(decode_owner_state_key(&owner_key.key).unwrap(), owner);
    assert_eq!(
        encode_owner_state(realm, callback).unwrap().as_slice(),
        callback_wire
    );
    assert_eq!(
        decode_owner_state(callback_wire).unwrap(),
        (realm, callback.as_slice())
    );

    let target = b"\x06\x00\x00\x00\x00\x00\x00\x00\x03";
    let token = b"\x06\x00\x00\x00\x00\x00\x00\x00\x04";
    let absent = b"\x01\x09\x06\x00\x00\x00\x00\x00\x00\x00\x03\x00\x00\x00\x00\x01";
    let present = b"\x01\x09\x06\x00\x00\x00\x00\x00\x00\x00\x03\x09\x06\x00\x00\x00\x00\x00\x00\x00\x04\x00\x00\x00\x01";
    for (token, bytes) in [
        (None, absent.as_slice()),
        (Some(token.as_slice()), present.as_slice()),
    ] {
        assert_eq!(CellFrame::encode(target, token, 1).unwrap(), bytes);
        let frame = CellFrame::decode(bytes).unwrap();
        assert_eq!(frame.target, target);
        assert_eq!(frame.token, token);
        assert_eq!(frame.held_width, 1);
        assert_eq!(decode_held(&[0], frame.held_width).unwrap(), [0]);
    }
    let cell_key = cell_key(owner, cell);
    let held_key = held_key(owner, cell);
    assert_eq!(cell_key.space, Space::Heap);
    assert_eq!(held_key.space, Space::Heap);
    assert_eq!(
        cell_key.key.as_slice(),
        b"\x20\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x15\x16\x17\x18"
    );
    assert_eq!(
        held_key.key.as_slice(),
        b"\x21\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x15\x16\x17\x18"
    );
    assert_eq!(decode_cell_key(&cell_key.key, 0x20).unwrap(), (owner, cell));
    assert_eq!(decode_cell_key(&held_key.key, 0x21).unwrap(), (owner, cell));
    let range = TokenRange::new(owner, token).unwrap();
    let index = range.index_key(cell);
    assert_eq!(index.space, Space::Heap);
    assert_eq!(index.key.as_slice(), b"\x22\x01\x02\x03\x04\x05\x06\x07\x08\x09\x06\x00\x00\x00\x00\x00\x00\x00\x04\x11\x12\x13\x14\x15\x16\x17\x18");
    assert_eq!(range.decode_index(&index, &[1], cell).unwrap(), cell);
    assert_eq!(range.deletion_keys(cell), [cell_key, held_key, index]);
}

#[test]
fn exact_range_delimits_common_intrinsic_prefixes() {
    let owner = object_id(1);
    let cell = cell_id(1);
    let short = b"\x07\x11FinalizationRegistry";
    let long = b"\x07\x11FinalizationRegistry.prototype";
    assert!(long.starts_with(short));
    let short = TokenRange::new(owner, short).unwrap();
    let long = TokenRange::new(owner, long).unwrap();
    assert_eq!(
        short.start.key.as_slice(),
        b"\x22\x00\x00\x00\x00\x00\x00\x00\x01\x16\x07\x11FinalizationRegistry"
    );
    assert_eq!(
        short.end.key.as_slice(),
        b"\x22\x00\x00\x00\x00\x00\x00\x00\x01\x16\x07\x11FinalizationRegistrz"
    );
    assert!(short.end.key < long.start.key);
    for (matching, nonmatching) in [(&short, &long), (&long, &short)] {
        let first = matching.index_key(cell);
        let last = matching.index_key(cell_id(u64::MAX));
        assert!(matching.start.key < first.key);
        assert!(first.key < last.key);
        assert!(last.key < matching.end.key);
        assert!(matching
            .decode_index(&nonmatching.index_key(cell), &[1], cell)
            .is_err());
    }
}

#[test]
fn maximum_widths_and_binary_token_prefix_carry() {
    let owner = object_id(1);
    let identity = [0x06, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
    let range = TokenRange::new(owner, &identity).unwrap();
    assert_eq!(range.token(), identity);
    assert_eq!(
        range.end.key.as_slice(),
        b"\x22\x00\x00\x00\x00\x00\x00\x00\x01\x09\x07"
    );
    assert!(range.index_key(cell_id(u64::MAX)).key < range.end.key);

    // The physical frame must honor the same bound at both reader and writer.
    let widest = [b'x'; 130];
    let state = encode_owner_state(0, &widest).unwrap();
    assert_eq!(state.len(), 143);
    assert_eq!(state.len(), MAX_OWNER_STATE_BYTES);
    assert_eq!(decode_owner_state(&state).unwrap(), (0, widest.as_slice()));
    assert!(encode_owner_state(0, &[]).is_err());
    assert!(encode_owner_state(0, &[b'x'; 131]).is_err());

    let frame = CellFrame::encode(&widest, Some(&widest), 131_073).unwrap();
    assert_eq!(frame.len(), 267);
    assert_eq!(frame.len(), MAX_ACTIVE_CELL_BYTES);
    assert_eq!(
        CellFrame::decode(&frame).unwrap().token,
        Some(widest.as_slice())
    );
    let index = TokenRange::new(owner, &widest)
        .unwrap()
        .index_key(cell_id(1));
    assert_eq!(index.key.len(), 148);
    assert_eq!(index.key.len(), MAX_TOKEN_INDEX_KEY_BYTES);
    for invalid in [&[][..], &[0; 2], &[0; 131]] {
        assert!(TokenRange::new(owner, invalid).is_err());
        assert!(CellFrame::encode(invalid, None, 1).is_err());
        assert!(CellFrame::encode(&widest, Some(invalid), 1).is_err());
    }
}

#[test]
fn malformed_frames_and_addresses_fail_instead_of_becoming_misses() {
    let owner = object_id(1);
    let cell = cell_id(2);
    let token = b"\x06\x00\x00\x00\x00\x00\x00\x00\x03";
    let good = CellFrame::encode(token, Some(token.as_slice()), 1).unwrap();
    for width in 0..good.len() {
        assert!(CellFrame::decode(&good[..width]).is_err(), "width {width}");
    }
    let mut trailing = good.clone();
    trailing.push(0);
    assert!(CellFrame::decode(&trailing).is_err());
    for (index, byte) in [(0, 2), (1, 0), (1, 131), (11, 2), (11, 131), (24, 0)] {
        let mut bad = good.clone();
        bad[index] = byte;
        assert!(CellFrame::decode(&bad).is_err(), "index {index}");
    }

    for width in [0, 131_074] {
        assert!(CellFrame::encode(token, Some(token.as_slice()), width).is_err());
    }
    let max = CellFrame::encode(token, None, 131_073).unwrap();
    assert_eq!(CellFrame::decode(&max).unwrap().held_width, 131_073);
    assert!(decode_held(&[], 1).is_err());
    assert!(decode_held(&[0, 0], 1).is_err());

    let state = encode_owner_state(1, b"\x07\x11FinalizationRegistry").unwrap();
    for width in 0..state.len() {
        assert!(
            decode_owner_state(&state[..width]).is_err(),
            "width {width}"
        );
    }
    let mut trailing = state;
    trailing.push(0);
    assert!(decode_owner_state(&trailing).is_err());

    let range = TokenRange::new(owner, token).unwrap();
    let index = range.index_key(cell);
    for marker in [&[][..], &[0], &[1, 0]] {
        assert!(range.decode_index(&index, marker, cell).is_err());
    }
    assert!(range.decode_index(&index, &[1], cell_id(1)).is_err());
    for key in [
        {
            let mut key = index.clone();
            key.key.push(0);
            key
        },
        {
            let mut key = index.clone();
            key.key.pop();
            key
        },
        {
            let mut key = index.clone();
            *key.key.last_mut().unwrap() = 0;
            key
        },
    ] {
        assert!(range.decode_index(&key, &[1], cell).is_err());
    }

    let malformed_owner = owner_state_key(object_id(0));
    assert!(decode_owner_state_key(&malformed_owner.key).is_err());
    let mut malformed_cell = cell_key(owner, cell);
    assert!(decode_cell_key(&malformed_cell.key, 0x21).is_err());
    *malformed_cell.key.last_mut().unwrap() = 0;
    assert!(decode_cell_key(&malformed_cell.key, 0x20).is_err());
}

#[test]
fn ordinal_carries_and_exhausts_without_wrapping() {
    let allocation = allocation_key();
    assert_eq!(allocation.space, Space::Allocation);
    assert_eq!(allocation.key.as_slice(), b"finalization-cell");
    assert_eq!(next_cell_id(None).unwrap().get(), 1);
    for (previous, next) in [
        (255_u64, 256),
        (u32::MAX.into(), 1 << 32),
        (u64::MAX - 1, u64::MAX),
    ] {
        assert_eq!(
            next_cell_id(Some(&previous.to_be_bytes())).unwrap().get(),
            next
        );
    }
    for invalid in [&[][..], &[0; 7], &[0; 8], &[0; 9], &[0xff; 8]] {
        assert!(next_cell_id(Some(invalid)).is_err());
    }
}

// check: FINALIZE68-POINTS-1
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn cell_intrinsic_spellings_are_canonical_only_in_profile_68() {
    use crate::{
        compiler::ScriptProfile,
        heap::value::{decode_value_for_profile, encode_value},
    };

    let candidate = ScriptProfile::FinalizationRegistry68;
    for name in [
        b"\x07\x11FinalizationRegistry".as_slice(),
        b"\x07\x11FinalizationRegistry.prototype",
        b"\x07\x11FinalizationRegistry.prototype.register",
        b"\x07\x11FinalizationRegistry.prototype.unregister",
    ] {
        let value = decode_value_for_profile(name, candidate).unwrap();
        assert!(matches!(value, crate::heap::Value::Native(_)));
        assert_eq!(encode_value(&value), name);
        for profile in [
            ScriptProfile::NumericGlobals66,
            ScriptProfile::WeakCollections67,
        ] {
            assert!(decode_value_for_profile(name, profile).is_err());
            assert!(decode_value_for_profile(b"\x07\x11Object", profile).is_ok());
        }
    }
}

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
#[test]
fn cleared_token_deletion_requires_cleanup_and_exact_companions() {
    use crate::{
        heap::{encode_value, Native, ObjectKind},
        store::{
            finalization_eligibility::{
                collection_key, records, Cell, CurrentIndex, Order, OwnerRange,
            },
            MemoryStore, Store, StoreErrorKind,
        },
        vm::create_finalization_cells_compartment,
    };

    struct Index {
        pending: Option<Cell>,
    }
    impl<G: StoreGroup> CurrentIndex<G> for Index {
        fn check_entry(&self, _: &G) -> Result<(), StoreError> {
            unreachable!("the point fixture does not open a delivery")
        }

        fn collection(&mut self, _: &mut G) -> Result<Option<NonZeroU64>, StoreError> {
            Ok(Some(cell_id(1)))
        }
        fn first(&mut self, _: &mut G, _: Order) -> Result<Option<Cell>, StoreError> {
            unreachable!("unregister uses the token index")
        }
        fn next(&mut self, _: &mut G, _: OwnerRange) -> Result<Option<Cell>, StoreError> {
            unreachable!("unregister uses the token index")
        }
        fn consumed(&mut self, _: &mut G, cell: Cell) -> Result<(), StoreError> {
            assert_eq!(self.pending.take(), Some(cell));
            Ok(())
        }
    }

    #[derive(PartialEq)]
    enum Case {
        HistoricalDelivery,
        WrongToken,
        MissingOwnerIndex,
        MissingTokenObject,
        WrongHeldWidth,
    }

    for case in [
        Case::HistoricalDelivery,
        Case::WrongToken,
        Case::MissingOwnerIndex,
        Case::MissingTokenObject,
        Case::WrongHeldWidth,
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = ScriptProfile::FinalizationRegistry68
            .manifest()
            .intrinsic("Object")
            .unwrap();
        let owner = heap
            .allocate_finalization_registry(
                1,
                &Value::Native(Native::from_manifest_id(object)),
                None,
            )
            .unwrap();
        let token = heap.allocate(ObjectKind::Ordinary).unwrap();
        let alternate = heap.allocate(ObjectKind::Ordinary).unwrap();
        let token_bytes = encode_value(&Value::Object(token));
        let alternate_bytes = encode_value(&Value::Object(alternate));
        let range = TokenRange::new(owner, &token_bytes).unwrap();
        let ordinal = cell_id(1);
        let cell = Cell {
            owner: owner.nonzero().unwrap(),
            order: Order {
                clearing_input: cell_id(1),
                ordinal,
            },
        };
        let frame = records::ClearedFrame {
            collection: cell_id(1),
            token: Some(if case == Case::WrongToken {
                &alternate_bytes
            } else {
                &token_bytes
            }),
            held_width: 1,
        }
        .encode()
        .unwrap();
        let (vat, vat_body) = records::vat_record(cell);
        let (ordered_owner, owner_body) = records::owner_record(cell);
        let mut writes = vec![
            Change::Put(allocation_key(), 1u64.to_be_bytes().to_vec()),
            Change::Put(collection_key(), 1u64.to_be_bytes().to_vec()),
            Change::Put(cell_key(owner, ordinal), frame.clone()),
            Change::Put(held_key(owner, ordinal), vec![0]),
            Change::Put(range.index_key(ordinal), TOKEN_INDEX_MARKER.to_vec()),
            Change::Put(vat, vat_body),
        ];
        if case != Case::MissingOwnerIndex {
            writes.push(Change::Put(ordered_owner, owner_body));
        }
        match case {
            Case::MissingTokenObject => writes.push(Change::Delete(object_key(token, 1))),
            Case::WrongHeldWidth => writes.push(Change::Put(held_key(owner, ordinal), vec![0, 0])),
            _ => {}
        }
        heap.stage(&writes).unwrap();

        let hit = || FinalizationTokenIndexHit {
            key: range.index_key(ordinal),
            marker: TOKEN_INDEX_MARKER.to_vec(),
        };
        let mut index = Index {
            pending: Some(cell),
        };
        if case != Case::HistoricalDelivery {
            heap.cleanup_index = Some(&mut index);
        }
        assert_eq!(
            heap.finalization_delete(&range, hit()).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(
            heap.group
                .read_bounded(&cell_key(owner, ordinal), MAX_ACTIVE_CELL_BYTES)
                .unwrap(),
            Some(frame)
        );
        assert_eq!(index.pending, Some(cell));
    }
}
