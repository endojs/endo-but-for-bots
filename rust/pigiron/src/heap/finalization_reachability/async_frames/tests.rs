use crate::{
    heap::{encode_value, Heap},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind, StoreGroup,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

use super::*;

fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let key: Vec<_> = name.encode_utf16().collect();
    let Value::Object(id) = Heap::new(group).get_property(global, &key).unwrap() else {
        panic!("missing guest object {name}");
    };
    id
}

fn point(space: Space, prefix: &[u8], id: u64, suffix: &[u8]) -> PointKey {
    PointKey {
        space,
        key: [prefix, &id.to_be_bytes(), suffix].concat(),
    }
}

#[test]
fn guest_ordinary_async_roots_and_slots_keep_distinct_frame_ownership() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
    let script = r#"
        globalThis.waiting = new Promise(() => {});
        globalThis.receiver = {};
        globalThis.kept = {};
        async function finish() { try { return kept; } finally { await waiting; } }
        async function walk() { for await (const value of [kept]) await waiting; }
        async function literal() { return { ...kept, later: await waiting }; }
        async function* generator() { await waiting; yield 1; }
        finish.call(receiver);
        walk();
        literal();
        generator().next();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let result = run_delivery(&mut group, 0, script, 200_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
    let global = compartment_global(&mut group, 0).unwrap().unwrap();
    let awaited = object(&mut group, global, "waiting");
    let receiver = object(&mut group, global, "receiver");
    let kept = object(&mut group, global, "kept");
    let finish = object(&mut group, global, "finish");
    let walk = object(&mut group, global, "walk");
    let literal = object(&mut group, global, "literal");

    let inventory = group.finalization_inventory().unwrap();
    let allowance = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut after = None;
    let mut roots = Vec::new();
    let mut frames = Vec::new();
    let mut slots = Vec::new();
    let mut reverse_owners = Vec::new();
    let mut generator_frames = 0;
    loop {
        let step = inventory.next_point(after.as_ref(), allowance);
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                let key = cursor.key();
                match decode_point(key, &value).unwrap() {
                    Some(Role::Root { continuation }) => roots.push(continuation),
                    Some(Role::Frame {
                        continuation,
                        header,
                    }) => {
                        let mut runnable = value.clone();
                        runnable[80] = 1;
                        assert_eq!(
                            decode_point(key, &runnable).err().unwrap().kind,
                            StoreErrorKind::Corrupt,
                        );
                        frames.push((continuation, header));
                    }
                    Some(Role::Slot {
                        continuation,
                        index,
                        slot,
                    }) => slots.push((continuation, index, slot)),
                    Some(Role::LiteralOwner {
                        target,
                        continuation,
                        index,
                    }) => reverse_owners.push((target, continuation, index)),
                    Some(Role::IteratorClose { .. }) => {
                        panic!("fixture has no active iterator close")
                    }
                    None if key.key.starts_with(b"script-async-generator-frame/") => {
                        generator_frames += 1
                    }
                    None => {}
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("fixture must fit inventory allowance"),
        }
    }
    assert_eq!(generator_frames, 1);
    assert_eq!(roots.len(), 3);
    assert_eq!(frames.len(), 3);
    let frame = |callee| {
        frames
            .iter()
            .find(|(_, header)| header.callee == callee)
            .unwrap()
    };
    for (continuation, header) in &frames {
        assert!(roots.contains(continuation));
        assert_eq!(header.artifact, artifact.identity());
        assert_eq!(header.home.0, 0);
        assert_eq!(header.global, global);
        assert_eq!(header.awaited.0.to_be_bytes(), awaited.to_bytes());
        assert!(matches!(header.owner, ResumeOwner::PendingReaction(_)));
        assert!(slots
            .iter()
            .any(|(id, _, slot)| *id == *continuation && matches!(slot, Slot::Scope(Some(_)))));
    }
    let (finish_frame, finish_header) = frame(finish);
    assert_eq!(finish_header.pending_count, Some(1));
    assert!(slots.iter().any(|(id, index, slot)| {
        id == finish_frame && *index == 0
            && matches!(slot, Slot::Value {encoding: ValueEncoding::Required, value: Value::Object(id)} if *id == receiver)
    }));
    assert!(slots.iter().any(|(id, index, slot)| {
        id == finish_frame && *index == 0
            && matches!(slot, Slot::Pending(PendingCompletion {kind: PendingKind::Return, value: Some(Value::Object(id)), ..}) if *id == kept)
    }));

    let (walk_frame, walk_header) = frame(walk);
    assert_eq!(walk_header.loop_count, 1);
    assert!(slots.iter().any(|(id, index, slot)| {
        id == walk_frame
            && *index == 0
            && matches!(
                slot,
                Slot::ForOf(SuspendedLoop {
                    adapted: true,
                    iterator: Value::Object(_),
                    ..
                })
            )
    }));

    let (literal_frame, literal_header) = frame(literal);
    assert_eq!(literal_header.literal_count, 1);
    let [(target, owner, index)] = reverse_owners.as_slice() else {
        panic!("expected one independently decoded object-literal owner");
    };
    assert_eq!(owner, literal_frame);
    assert!(slots.iter().any(|(id, slot_index, slot)| {
        id == literal_frame
            && slot_index == index
            && matches!(slot, Slot::Literal(literal) if literal.target == *target)
    }));
}

#[test]
fn async_slot_metadata_keeps_positions_and_join_identities_separate() {
    use crate::heap::continuation::ReferenceBase;

    let slot = |prefix, bytes: &[u8]| {
        decode_point(
            &point(Space::Execution, prefix, 2, &3u32.to_be_bytes()),
            bytes,
        )
        .unwrap()
        .unwrap()
    };
    let indexed_record = [&7u32.to_be_bytes()[..], &11u64.to_be_bytes()].concat();
    assert!(matches!(
        slot(b"script-async-for-in/", &indexed_record),
        Role::Slot {
            continuation: ContinuationId(2),
            index: 3,
            slot: Slot::ForIn(SuspendedForIn {
                acquire_offset: 7,
                enumeration: 11
            }),
        }
    ));
    assert!(matches!(
        slot(b"script-async-spread/", &indexed_record),
        Role::Slot {
            continuation: ContinuationId(2),
            index: 3,
            slot: Slot::Spread(SuspendedSpread {
                begin_offset: 7,
                builder: 11
            }),
        }
    ));
    let done = [&7u32.to_be_bytes()[..], &[1]].concat();
    assert!(matches!(
        slot(b"script-async-binding-iterator/", &done),
        Role::Slot {
            continuation: ContinuationId(2),
            index: 3,
            slot: Slot::Pattern(SuspendedPattern::Done { acquire_offset: 7 }),
        }
    ));
    let reference = [&7u32.to_be_bytes()[..], &[0], &11u64.to_be_bytes()].concat();
    assert!(matches!(
        slot(b"script-async-binding-reference/", &reference),
        Role::Slot {
            continuation: ContinuationId(2), index: 3,
            slot: Slot::Reference(SuspendedReference { resolve_offset: 7, base: ReferenceBase::Scope(scope) }),
        } if scope == ObjectId::from_bytes(11u64.to_be_bytes())
    ));
}

#[test]
fn malformed_async_records_fail_at_the_local_boundary_and_generators_stay_unclassified() {
    let id = 1;
    let zero_slot = 0u32.to_be_bytes();
    let close_key = point(Space::Execution, ASYNC_CLOSE_PREFIX, id, &[]);
    let close = [
        &9u32.to_be_bytes()[..],
        &[1],
        &u32::MAX.to_be_bytes(),
        &[1],
        &encode_value(&Value::Undefined),
    ]
    .concat();
    assert!(matches!(
        decode_point(&close_key, &close).unwrap(),
        Some(Role::IteratorClose {
            continuation: ContinuationId(1),
            acquire_offset: 9,
            kind: PendingKind::Return,
            value: Value::Undefined,
        })
    ));

    let cases = [
        (point(Space::Root, ROOT, 0, &[]), vec![1]),
        (point(Space::Root, ROOT, id, &[0]), vec![1]),
        (point(Space::Root, ROOT, id, &[]), vec![0]),
        (point(Space::Execution, FRAME, id, &[]), vec![0; 8]),
        (
            point(
                Space::Execution,
                b"script-async-scope/",
                id,
                &MAX_SCOPES.to_be_bytes(),
            ),
            vec![0],
        ),
        (
            point(Space::Execution, b"script-async-value/", id, &zero_slot),
            vec![1, 0],
        ),
        (
            point(
                Space::Execution,
                b"script-async-value/",
                id,
                &1u32.to_be_bytes(),
            ),
            vec![1],
        ),
        (
            point(Space::Execution, b"script-async-pending/", id, &zero_slot),
            close[..PENDING_PREFIX_BYTES].to_vec(),
        ),
        (
            point(Space::Execution, b"script-async-for-of/", id, &zero_slot),
            vec![0; FOR_OF_PREFIX_BYTES],
        ),
        (
            point(
                Space::Execution,
                b"script-async-binding-reference/",
                id,
                &zero_slot,
            ),
            vec![0, 0, 0, 0, 4],
        ),
        (point(Space::Execution, LITERAL_OWNER, id, &[]), vec![0; 12]),
        (close_key, close[..close.len() - 1].to_vec()),
    ];
    for (key, record) in cases {
        assert_eq!(
            decode_point(&key, &record).err().unwrap().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    for name in [
        b"script-generator-frame/".as_slice(),
        b"script-async-generator-frame/",
        b"script-async-from-sync-handler/",
    ] {
        assert!(decode_point(&point(Space::Execution, name, id, &[]), &[])
            .unwrap()
            .is_none());
    }
    let generator_owner = [&[2][..], &id.to_be_bytes(), &zero_slot].concat();
    assert!(decode_point(
        &point(Space::Execution, LITERAL_OWNER, id, &[]),
        &generator_owner
    )
    .unwrap()
    .is_none());
}

#[test]
fn edge_free_value_and_reverse_owner_still_report_their_coordinates() {
    use crate::store::finalization_inventory::{local_references, AsyncSlotKind, LocalFact};
    let key = point(
        Space::Execution,
        b"script-async-value/",
        17,
        &2u32.to_be_bytes(),
    );
    for (record, encoding) in [
        (vec![0], ValueEncoding::Empty),
        (vec![1, 0], ValueEncoding::PresentOptional),
        (encode_value(&Value::Bool(true)), ValueEncoding::Required),
    ] {
        assert_eq!(
            local_references(&key, &record).unwrap().unwrap(),
            [LocalFact::AsyncSlot {
                continuation: 17,
                index: 2,
                kind: AsyncSlotKind::Value(encoding)
            }]
        );
    }
    let key = point(Space::Execution, LITERAL_OWNER, 23, &[]);
    let bytes = [&17u64.to_be_bytes()[..], &3u32.to_be_bytes()].concat();
    assert_eq!(
        local_references(&key, &bytes).unwrap().unwrap(),
        [LocalFact::AsyncLiteralOwner {
            target: ObjectId::read(&23u64.to_be_bytes()).unwrap(),
            continuation: 17,
            index: 3
        }]
    );
}
