use crate::{
    heap::{continuation::GeneratorHeader, encode_value, finalization_reachability::PROFILE},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

use super::*;

fn point(space: Space, prefix: &[u8], owner: u64, suffix: &[u8]) -> PointKey {
    PointKey {
        space,
        key: [prefix, &owner.to_be_bytes(), suffix].concat(),
    }
}

#[test]
fn guest_suspensions_expose_delegates_close_and_discriminated_literal_owners() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
    let script = r#"
        const kept = {};
        const waiting = new Promise(() => {});
        function* syncDelegate() { yield* [kept]; }
        const sync = syncDelegate();
        sync.next();
        async function* asyncDelegate() { yield* [waiting]; }
        asyncDelegate().next();
        async function* asyncClose() {
            const stream = {
                [Symbol.asyncIterator]() { return this; },
                next() { return Promise.resolve({ done: false, value: 1 }); },
                return() { return waiting; }
            };
            for await (const value of stream) break;
        }
        asyncClose().next();
        function* syncLiteral() { return { ...kept, later: yield 1 }; }
        syncLiteral().next();
        async function* asyncLiteral() { return { ...kept, later: await waiting }; }
        asyncLiteral().next();
        async function ordinary() { return { ...kept, later: await waiting }; }
        ordinary();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let completion = run_delivery(&mut group, 0, script, 400_000).unwrap();
    assert!(
        matches!(completion, DeliveryProgress::Quiescent { .. }),
        "{completion:?}"
    );

    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut after = None;
    let mut sync_frame = Vec::new();
    let mut async_frame = Vec::new();
    let mut delegates = Vec::new();
    let mut close = Vec::new();
    let mut slots = Vec::new();
    let mut reverse = Vec::new();
    let mut ordinary_owners = 0;
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                let key = cursor.key();
                if key.space == Space::Execution {
                    if let Some(id) = key.key.strip_prefix(b"script-generator-frame/") {
                        let owner = SuspensionId::Generator(ObjectId::read(id).unwrap());
                        let frame = GeneratorHeader::decode(&value, true).unwrap();
                        sync_frame.push((owner, frame));
                    }
                    if let Some(id) = key.key.strip_prefix(b"script-async-generator-frame/") {
                        let owner = async_owner(id).unwrap();
                        let frame =
                            crate::heap::async_generators::FrameHeader::decode(&value).unwrap();
                        async_frame.push((owner, frame));
                    }
                }
                match decode_point(key, &value).unwrap() {
                    Some(Role::Delegate {
                        owner,
                        site_offset,
                        adapted,
                        iterator,
                        next,
                    }) => {
                        assert!(matches!(iterator, Value::Object(_)));
                        assert!(matches!(next, Value::Native(_) | Value::Object(_)));
                        delegates.push((owner, site_offset, adapted));
                    }
                    Some(Role::IteratorClose {
                        owner,
                        acquire_offset,
                        kind,
                        value,
                    }) => {
                        assert!(matches!(kind, PendingKind::Break(_)));
                        close.push((owner, acquire_offset, value));
                    }
                    Some(Role::Slot { owner, index, slot }) => slots.push((owner, index, slot)),
                    Some(Role::LiteralOwner {
                        target,
                        owner,
                        index,
                    }) => reverse.push((target, owner, index)),
                    None if key.key.starts_with(LITERAL_OWNER) => ordinary_owners += 1,
                    None => {}
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("fixture should fit inventory allowance"),
        }
    }
    assert_eq!(ordinary_owners, 1);
    assert_eq!(sync_frame.len(), 2);
    assert_eq!(async_frame.len(), 3);
    assert_eq!(delegates.len(), 2);
    for (owner, offset, adapted) in delegates {
        match owner {
            SuspensionId::Generator(_) => {
                assert!(!adapted);
                assert_eq!(offset, None);
                assert!(sync_frame.iter().any(|(frame, _)| *frame == owner));
            }
            SuspensionId::AsyncGenerator(_) => {
                assert!(adapted);
                assert!(async_frame.iter().any(|(frame, header)| {
                    *frame == owner && Some(header.layout.offset) == offset
                }));
            }
            SuspensionId::Async(_) => panic!("ordinary async frame cannot delegate"),
        }
    }
    let [(owner, _, value)] = close.as_slice() else {
        panic!("expected one async generator close")
    };
    assert!(async_frame.iter().any(|(frame, header)| {
        frame == owner && header.mode == crate::compiler::AsyncGeneratorMode::LoopClose
    }));
    assert!(matches!(value, Value::Undefined));
    assert_eq!(reverse.len(), 2);
    for (target, frame, index) in reverse {
        assert!(slots.iter().any(|(owner, slot_index, slot)| {
            *owner == frame
                && *slot_index == index
                && matches!(slot, Slot::Literal(literal) if literal.target == target)
        }));
    }
}

#[test]
fn table_identity_and_value_framing_are_exact_without_establishing_membership() {
    let id = 7u64;
    let index = 0u32.to_be_bytes();
    let sync = point(Space::Execution, b"script-generator-value/", id, &index);
    let async_generator = point(
        Space::Execution,
        b"script-async-generator-value/",
        id,
        &index,
    );
    let ordinary = point(Space::Execution, b"script-async-value/", id, &index);
    for (key, expected) in [
        (
            sync.clone(),
            SuspensionId::Generator(ObjectId::from_bytes(id.to_be_bytes())),
        ),
        (
            async_generator.clone(),
            SuspensionId::AsyncGenerator(ContinuationId(id)),
        ),
    ] {
        assert!(
            matches!(decode_point(&key, &encode_value(&Value::Undefined)).unwrap(),
            Some(Role::Slot { owner, index: 0, slot: Slot::Value { value: Value::Undefined, .. } }) if owner == expected)
        );
    }
    assert!(decode_point(&ordinary, &[0]).unwrap().is_none());

    let noncanonical_map = [&[7, 17][..], b"Map"].concat();
    assert!(decode_point(&async_generator, &noncanonical_map).is_err());

    let cases = [
        (
            point(Space::Execution, b"script-generator-delegate/", id, &[]),
            vec![0, 0, 0, 1, 0, 0],
        ),
        (
            point(
                Space::Execution,
                b"script-async-generator-delegate/",
                id,
                &[],
            ),
            vec![0, 0, 0, 0, 2],
        ),
        (
            point(Space::Execution, b"script-async-generator-close/", id, &[]),
            vec![0; 10],
        ),
        (
            point(Space::Execution, b"script-generator-scope/", 0, &index),
            vec![0],
        ),
        (
            point(Space::Execution, LITERAL_OWNER, id, &[]),
            [&[3][..], &id.to_be_bytes(), &index].concat(),
        ),
        (
            point(Space::Execution, LITERAL_OWNER, id, &[]),
            [&[2][..], &[0u8; 8], &index].concat(),
        ),
        (
            point(Space::Execution, b"script-generator-for-of/", id, &index),
            [
                &[0, 0, 0, 0, 1][..],
                &9u32.to_be_bytes(),
                &encode_value(&Value::Object(ObjectId::from_bytes(id.to_be_bytes()))),
                &[0],
            ]
            .concat(),
        ),
    ];
    for (key, bytes) in cases {
        assert_eq!(
            decode_point(&key, &bytes).err().unwrap().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    assert!(decode_point(
        &point(Space::Root, b"script-generator-value/", id, &index),
        &[0]
    )
    .unwrap()
    .is_none());
}
