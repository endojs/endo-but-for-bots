use super::*;

const PROFILE: ScriptProfile = ScriptProfile::ArraySearch65;
const OWNER: [u8; 8] = 1u64.to_be_bytes();
const ORDINAL: [u8; 8] = 2u64.to_be_bytes();
const SEARCH: &[u8] = b"\x07\x11Array.prototype.indexOf";
const INVALID: &[u8] = b"\x07\x11Array.prototype.indexof";
const MAP: &[u8] = &[7, 1];
const MAP_ALIAS: &[u8] = b"\x07\x11Map";

fn point(space: Space, fields: &[&[u8]]) -> PointKey {
    PointKey {
        space,
        key: fields.concat(),
    }
}

fn private_key(receiver: &[u8]) -> PointKey {
    point(
        Space::Execution,
        &[
            PRIVATE_ELEMENT_PREFIX,
            &u16::try_from(receiver.len()).unwrap().to_be_bytes(),
            receiver,
            &OWNER,
            &[0; 4],
        ],
    )
}

// check: ARRSEARCH65-STATE-1
#[test]
fn validates_private_receiver_for_each_element_kind() {
    for record in [&[0, 0][..], &[1], &[2]] {
        for valid in [SEARCH, MAP] {
            validate_local_point(PROFILE, &private_key(valid), record).unwrap();
        }
        for invalid in [INVALID, MAP_ALIAS] {
            assert!(validate_local_point(PROFILE, &private_key(invalid), record).is_err());
        }
    }
    let on_map = private_key(MAP);
    for valid in [SEARCH, MAP] {
        validate_local_point(PROFILE, &on_map, &[&[0][..], valid].concat()).unwrap();
    }
    for invalid in [INVALID, MAP_ALIAS] {
        assert!(validate_local_point(PROFILE, &on_map, &[&[0][..], invalid].concat()).is_err());
    }
}

// check: ARRSEARCH65-STATE-1
#[test]
fn collection_keys_require_canonical_encodings_but_map_values_keep_legacy_aliases() {
    for encoding in [SEARCH, MAP, INVALID, MAP_ALIAS] {
        let map_entry = point(Space::Heap, &[&[ENTRY_PREFIX], &OWNER, &[0; 8], encoding]);
        let set_member = point(Space::Heap, &[&[set::MEMBER], &OWNER, &[0; 8], encoding]);
        let map_order = point(Space::Heap, &[&[ORDER_PREFIX], &OWNER, &[0; 8], &ORDINAL]);
        let set_order = point(Space::Heap, &[&[set::ORDER], &OWNER, &[0; 8], &ORDINAL]);
        let entry = [&ORDINAL[..], MAP_ALIAS].concat();
        for (key, record) in [
            (&map_entry, entry.as_slice()),
            (&set_member, ORDINAL.as_slice()),
            (&map_order, encoding),
            (&set_order, encoding),
        ] {
            assert_eq!(
                validate_local_point(PROFILE, key, record).is_ok(),
                encoding == SEARCH || encoding == MAP,
                "{key:?}",
            );
        }
    }
}

fn delegate_record(iterator: &[u8], next: &[u8]) -> Vec<u8> {
    [
        u32::try_from(iterator.len())
            .unwrap()
            .to_be_bytes()
            .as_slice(),
        iterator,
        next,
    ]
    .concat()
}

// check: ARRSEARCH65-STATE-1
#[test]
fn validates_canonical_spread_request_and_delegate_references() {
    let callee = spread::spread_key(spread::SPREAD_CALLEE_PREFIX, 1, None);
    let receiver = spread::spread_key(spread::SPREAD_RECEIVER_PREFIX, 1, None);
    let entry = spread::spread_key(spread::SPREAD_ENTRY_PREFIX, 1, Some(0));
    let request = async_generators::key(b"-request/", 1, &ORDINAL);
    let delegate = point(Space::Execution, &[b"script-generator-delegate/", &OWNER]);
    for encoding in [SEARCH, MAP, INVALID, MAP_ALIAS] {
        let spread_item = [&[0; 4][..], encoding].concat();
        let request_record = [&[0][..], &OWNER, encoding].concat();
        let iterator_record = delegate_record(encoding, SEARCH);
        let next_record = delegate_record(SEARCH, encoding);
        for (key, record) in [
            (&callee, encoding),
            (&receiver, encoding),
            (&entry, spread_item.as_slice()),
            (&request, request_record.as_slice()),
            (&delegate, iterator_record.as_slice()),
            (&delegate, next_record.as_slice()),
        ] {
            assert_eq!(
                validate_local_point(PROFILE, key, record).is_ok(),
                encoding == SEARCH || encoding == MAP,
                "{key:?}",
            );
        }
    }
}

// check: ARRSEARCH65-STATE-1
#[test]
fn async_generator_suspension_uses_its_own_canonical_layout() {
    let delegate = async_generators::key(b"-delegate/", 1, &[]);
    let value = async_generators::key(b"-value/", 1, &[0; 4]);
    let pending = async_generators::key(b"-pending/", 1, &[0; 4]);
    let plain_value = point(Space::Execution, &[b"script-async-value/", &OWNER, &[0; 4]]);
    let plain_pending = point(
        Space::Execution,
        &[b"script-async-pending/", &OWNER, &[0; 4]],
    );
    let close = point(
        Space::Execution,
        &[continuation::ASYNC_CLOSE_PREFIX, &OWNER],
    );
    for encoding in [SEARCH, MAP, INVALID, MAP_ALIAS] {
        let async_delegate = [&[0; 5][..], delegate_record(encoding, SEARCH).as_slice()].concat();
        let completion = [&[0; 9][..], &[1], encoding].concat();
        for (key, record) in [
            (&delegate, async_delegate.as_slice()),
            (&value, encoding),
            (&pending, completion.as_slice()),
            (&close, completion.as_slice()),
        ] {
            assert_eq!(
                validate_local_point(PROFILE, key, record).is_ok(),
                encoding == SEARCH || encoding == MAP,
                "{key:?}",
            );
        }
        assert_eq!(
            validate_local_point(PROFILE, &plain_value, encoding).is_ok(),
            encoding != INVALID,
        );
        assert_eq!(
            validate_local_point(PROFILE, &plain_pending, &completion).is_ok(),
            encoding != INVALID,
        );
    }
}
