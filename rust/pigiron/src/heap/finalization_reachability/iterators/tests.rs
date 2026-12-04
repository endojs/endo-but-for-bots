use super::*;

use crate::{
    heap::{encode_value, object_key, Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        memory::MemoryGroup,
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

fn execute(group: &mut MemoryGroup<'_>, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    let progress = run_delivery(group, 1, source, 200_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn global_object(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> ObjectId {
    let key: Vec<_> = name.encode_utf16().collect();
    let Value::Object(id) = Heap::new(group).get_property(global, &key).unwrap() else {
        panic!("expected object at {name}");
    };
    id
}

fn roles(group: &MemoryGroup<'_>) -> Vec<Role> {
    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 64,
        logical_bytes: 1 << 20,
    };
    let mut after = None;
    let mut roles = Vec::new();
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                roles.extend(decode_point(cursor.key(), &value).unwrap());
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return roles,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }
}

#[test]
fn native_iterators_preserve_only_the_live_captured_receiver() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    execute(
        &mut group,
        r#"
            globalThis.array = [1, 2];
            globalThis.arrayIterator = array.entries();
            arrayIterator.next();
            globalThis.intrinsicIterator = Array.prototype.values.call(Array.prototype);
            globalThis.original = new String("😀x");
            globalThis.stringIterator = original[Symbol.iterator]();
            stringIterator.next();
        "#,
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let array = global_object(&mut group, global, "array");
    let array_iterator = global_object(&mut group, global, "arrayIterator");
    let intrinsic_iterator = global_object(&mut group, global, "intrinsicIterator");
    let original = global_object(&mut group, global, "original");
    let string_iterator = global_object(&mut group, global, "stringIterator");
    let mut before = roles(&group);
    assert!(before.contains(&Role::ArrayCursor {
        owner: array_iterator,
        cursor: Some(ArrayCursor {
            receiver: Identity::Object(array),
            index: 1
        }),
    }));
    assert!(before.contains(&Role::ArrayCursor {
        owner: intrinsic_iterator,
        cursor: Some(ArrayCursor {
            receiver: Identity::Intrinsic(PROFILE.manifest().intrinsic("Array.prototype").unwrap()),
            index: 0,
        }),
    }));
    assert!(before.contains(&Role::StringCursor {
        owner: string_iterator,
        cursor: Some(StringCursor {
            length: 3,
            offset: 2,
            first_chunk: 0
        }),
    }));
    assert!(before.contains(&Role::StringSource {
        owner: string_iterator,
        index: 0,
        units: 3
    }));
    assert!(before.contains(&Role::StringDataHeader {
        owner: original,
        length: 3
    }));
    assert!(before.contains(&Role::StringData {
        owner: original,
        index: 0,
        units: 3
    }));

    execute(&mut group, "arrayIterator.next(); arrayIterator.next(); stringIterator.next(); globalThis.original = undefined;");
    before = roles(&group);
    assert!(before.contains(&Role::ArrayCursor {
        owner: array_iterator,
        cursor: None
    }));
    assert!(before.contains(&Role::StringCursor {
        owner: string_iterator,
        cursor: Some(StringCursor {
            length: 3,
            offset: 3,
            first_chunk: 1
        }),
    }));
    assert!(!before
        .iter()
        .any(|role| matches!(role, Role::StringSource { owner, .. } if *owner == string_iterator)));

    execute(&mut group, "stringIterator.next();");
    assert!(roles(&group).contains(&Role::StringCursor {
        owner: string_iterator,
        cursor: None
    }));
}

#[test]
fn native_boxed_primitives_and_regexp_keep_scalar_state() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    execute(
        &mut group,
        r#"
            globalThis.boolean = new Boolean(true);
            globalThis.number = new Number(-0);
            globalThis.regexp = new RegExp("ab", "ig");
        "#,
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let boolean = global_object(&mut group, global, "boolean");
    let number = global_object(&mut group, global, "number");
    let regexp = global_object(&mut group, global, "regexp");
    let roles = roles(&group);
    assert!(roles.contains(&Role::BoxedBoolean {
        owner: boolean,
        value: true
    }));
    assert!(roles.contains(&Role::BoxedNumber {
        owner: number,
        bits: (-0.0f64).to_bits()
    }));
    assert!(roles.contains(&Role::RegExpHeader {
        owner: regexp,
        body_units: 2,
        flags: b"ig".to_vec()
    }));
    assert!(roles.contains(&Role::RegExpSource {
        owner: regexp,
        units: 2
    }));
}

fn regexp_point(prefix: &[u8], owner: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [prefix, &owner.to_bytes()].concat(),
    }
}

#[test]
fn malformed_iterator_scalar_and_regexp_records_fail_closed() {
    let owner = ObjectId::read(&1u64.to_be_bytes()).unwrap();
    let mut too_far = vec![1];
    too_far.extend((array_iterator::MAX_ITERATION_LENGTH + 1).to_be_bytes());
    too_far.extend(encode_value(&Value::Object(owner)));
    let invalid_receiver = [&[1][..], &[0; 8], &[0]].concat();
    let mut string_key = object_key(owner, string_object::STRING_DATA_PREFIX);
    string_key.key.extend(0u32.to_be_bytes());
    let bad_string_header = [&[9][..], &(MAX_STRING_UNITS as u32 + 1).to_be_bytes()].concat();
    let bad_number = [
        &[boxed_scalar::NUMBER_TAG][..],
        &0x7ff8_0000_0000_0001u64.to_be_bytes(),
    ]
    .concat();
    for (key, value) in [
        (object_key(owner, array_iterator::CURSOR_PREFIX), vec![0, 0]),
        (object_key(owner, array_iterator::CURSOR_PREFIX), too_far),
        (
            object_key(owner, array_iterator::CURSOR_PREFIX),
            invalid_receiver,
        ),
        (
            object_key(owner, string_iterator::CURSOR_PREFIX),
            vec![1, 0, 0, 0, 1, 0, 0, 0, 2],
        ),
        (
            string_iterator::chunk_key(owner, MAX_STRING_UNITS as u32 / CHUNK_UNITS),
            vec![0, 0],
        ),
        (string_iterator::chunk_key(owner, 0), vec![]),
        (string_key, vec![0]),
        (object_key(owner, 1), vec![boxed_scalar::BOOLEAN_TAG, 2]),
        (object_key(owner, 1), bad_string_header),
        (object_key(owner, 1), bad_number),
        (
            regexp_point(regexp::HEADER_PREFIX, owner),
            vec![1, 0, 0, 0, 0, 2, b'g', b'g'],
        ),
        (
            regexp_point(regexp::HEADER_PREFIX, owner),
            vec![1, 0, 0, 0, 0, 1, b'v'],
        ),
        (regexp_point(regexp::SOURCE_PREFIX, owner), vec![0]),
    ] {
        assert_eq!(
            decode_point(&key, &value).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    let mut unrelated = regexp_point(regexp::HEADER_PREFIX, owner);
    unrelated.space = Space::Code;
    assert_eq!(decode_point(&unrelated, &[]).unwrap(), None);
}
