use super::*;
use pigiron_promise_codec::{self as codec, ResolverGateId};
use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, ContinuationId, PromiseId, ValueId,
};

use crate::{
    heap::{encode_value, object_key, Native, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

fn object_id(id: u64) -> ObjectId {
    ObjectId::from_bytes(id.to_be_bytes())
}

fn execution(key: Vec<u8>) -> PointKey {
    PointKey {
        space: Space::Execution,
        key,
    }
}

fn header(image: &mut Image, id: u64, object: Object) {
    image
        .observe(&object_key(object_id(id), 1), &object.encode())
        .unwrap();
}

fn realm(image: &mut Image, home: u64, global: u64) {
    header(image, global, Object::Ordinary);
    image
        .observe(&compartment::compartment_key(home), &global.to_be_bytes())
        .unwrap();
}

fn promise(image: &mut Image, id: u64, state: PromiseState) {
    header(image, id, Object::Promise);
    image
        .observe(
            &execution(codec::promise_state_key(PromiseId(id)).to_vec()),
            codec::encode_promise_state(state).as_slice(),
        )
        .unwrap();
}

fn resolver(image: &mut Image, function: u64, promise: u64, gate: u64, reject: bool, home: u64) {
    header(image, function, Object::Function);
    let mut record = [0u8; 25];
    record[..8].copy_from_slice(&promise.to_be_bytes());
    record[8..16].copy_from_slice(&gate.to_be_bytes());
    record[16] = u8::from(reject);
    record[17..].copy_from_slice(&home.to_be_bytes());
    image
        .observe(&promise::resolver_key(object_id(function)), &record)
        .unwrap();
}

fn gate(image: &mut Image, id: u64, state: ResolverGate) {
    image
        .observe(
            &execution(codec::resolver_gate_key(ResolverGateId(id)).to_vec()),
            codec::encode_resolver_gate(state).as_slice(),
        )
        .unwrap();
}

fn state_fixture() -> Image {
    let mut image = Image::default();
    image.observe_role(Role::Queue { head: 5 }).unwrap();
    image
        .observe(&promise::allocation_key(), &100u64.to_be_bytes())
        .unwrap();
    realm(&mut image, 1, 1);
    realm(&mut image, 2, 2);
    image
}

fn branch(handler: Option<Handler>, capability: Option<u64>) -> Branch {
    Branch {
        home: CompartmentId(1),
        handler,
        result: capability.map(CapabilityId),
    }
}

fn reaction(image: &mut Image, id: u64, index: u64, reaction: PendingReaction) {
    image
        .observe_role(Role::Reaction {
            promise: PromiseId(id),
            index,
            reaction,
        })
        .unwrap();
}

fn verify_corrupt(image: &Image, key: Key) {
    assert_eq!(image.verify(key).unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn guest_scheduler_points_join_across_pending_then_and_resume_reactions() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    create_finalization_cells_compartment(&mut group, 2, &[]).unwrap();
    let script = r#"
        globalThis.pending = new Promise(resolve => { globalThis.resolve = resolve; });
        globalThis.handler = Proxy.revocable(value => value, {});
        globalThis.next = pending.then(handler.proxy, value => value);
        handler.revoke();
        async function awaiting() { return await pending; }
        globalThis.awaited = awaiting();
        globalThis.done = Promise.resolve(7);
    "#;
    let program = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &program, PROFILE).unwrap();
    let progress = run_delivery(&mut group, 1, script, 400_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );

    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 64,
        logical_bytes: 1 << 20,
    };
    let mut cursor = None;
    let mut image = Image::default();
    loop {
        match inventory
            .next_point(cursor.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point {
                cursor: next,
                value,
            } => {
                image.observe(next.key(), &value).unwrap();
                cursor = Some(next);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }

    let mut after = None;
    let mut then_count = 0;
    let mut resume_count = 0;
    let mut gate_count = 0;
    while let Some(key) = image.next_key(after) {
        assert!(after.is_none_or(|previous| previous < key));
        let joined = image
            .verify(key)
            .unwrap_or_else(|error| panic!("{key:?}: {error}"));
        if matches!((key, joined), (Key::Reaction(_, _), Joined::Complete)) {
            then_count += 1;
        }
        if matches!(joined, Joined::NeedsContinuation { .. }) {
            resume_count += 1;
        }
        if matches!(key, Key::Gate(_)) {
            gate_count += 1;
        }
        after = Some(key);
    }
    assert_eq!(then_count, 1);
    assert_eq!(resume_count, 1);
    assert!(gate_count >= 4);

    let (&(promise, index), reaction) = image
        .reactions
        .iter_mut()
        .find(|(_, reaction)| matches!(reaction, PendingReaction::Then { .. }))
        .unwrap();
    let PendingReaction::Then {
        fulfilled,
        rejected,
    } = reaction
    else {
        unreachable!();
    };
    assert!(matches!(fulfilled.handler, Some(Handler::Stored(_))));
    assert!(matches!(rejected.handler, Some(Handler::Stored(_))));
    fulfilled.home = CompartmentId(2);
    rejected.home = CompartmentId(2);
    let error = image.verify(Key::Reaction(promise, index)).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("registration home"));
}

#[test]
fn queue_cardinality_and_orphan_reactions_fail_without_scanning_holes() {
    let empty = Image::default();
    assert_eq!(empty.next_key(None), Some(Key::Queue));
    verify_corrupt(&empty, Key::Queue);

    let mut image = state_fixture();
    promise(&mut image, 10, PromiseState::Pending { count: 2 });
    let resume = PendingReaction::Resume {
        home: CompartmentId(1),
        continuation: ContinuationId(9),
    };
    reaction(&mut image, 10, 0, resume);
    reaction(&mut image, 10, 2, resume);
    reaction(&mut image, 99, 0, resume);
    assert_eq!(image.verify(Key::Queue).unwrap(), Joined::Complete);
    verify_corrupt(&image, Key::State(10));
    verify_corrupt(&image, Key::Reaction(10, 2));
    verify_corrupt(&image, Key::Reaction(99, 0));

    header(&mut image, 11, Object::Promise);
    verify_corrupt(&image, Key::State(11));
    promise(
        &mut image,
        12,
        PromiseState::Settled(Completion::Fulfill(ValueId(4))),
    );
    verify_corrupt(&image, Key::State(12));
    image
        .observe(&promise::value_key(ValueId(4)), &[0])
        .unwrap();
    assert_eq!(image.verify(Key::State(12)).unwrap(), Joined::Complete);
    reaction(&mut image, 12, 0, resume);
    verify_corrupt(&image, Key::State(12));
}

#[test]
fn gates_capabilities_and_handler_homes_are_verified_independently() {
    let mut image = state_fixture();
    promise(&mut image, 10, PromiseState::Pending { count: 3 });
    gate(&mut image, 1, ResolverGate::Open);
    gate(&mut image, 2, ResolverGate::Used);
    resolver(&mut image, 11, 10, 1, false, 1);
    resolver(&mut image, 12, 10, 1, true, 1);
    resolver(&mut image, 13, 10, 2, false, 2);
    resolver(&mut image, 14, 10, 2, true, 2);
    for key in [
        Key::Gate(1),
        Key::Gate(2),
        Key::Resolver(object_id(11)),
        Key::Resolver(object_id(14)),
    ] {
        assert_eq!(image.verify(key).unwrap(), Joined::Complete);
    }

    image
        .observe_role(Role::Capability {
            id: CapabilityId(3),
            links: Links::Intrinsic {
                promise: PromiseId(10),
                resolve: object_id(11),
                reject: object_id(12),
            },
        })
        .unwrap();
    image
        .observe_role(Role::Capability {
            id: CapabilityId(4),
            links: Links::Intrinsic {
                promise: PromiseId(10),
                resolve: object_id(11),
                reject: object_id(14),
            },
        })
        .unwrap();
    verify_corrupt(&image, Key::Capability(4));

    let authority = object_id(17);
    header(&mut image, 17, Object::Function);
    image
        .observe(
            &promise::endowment_home_key(authority, 81),
            &2u64.to_be_bytes(),
        )
        .unwrap();
    image
        .observe(
            &promise::value_key(ValueId(5)),
            &encode_value(&Value::Native(Native::ByteOut {
                identity: authority,
                tag: 81,
            })),
        )
        .unwrap();
    image
        .observe(&promise::value_key(ValueId(6)), &[1])
        .unwrap();

    reaction(
        &mut image,
        10,
        0,
        PendingReaction::Then {
            fulfilled: branch(Some(Handler::Stored(CallableId(5))), Some(3)),
            rejected: branch(None, Some(3)),
        },
    );
    reaction(
        &mut image,
        10,
        1,
        PendingReaction::Then {
            fulfilled: branch(Some(Handler::Stored(CallableId(6))), Some(3)),
            rejected: branch(None, Some(3)),
        },
    );
    reaction(
        &mut image,
        10,
        2,
        PendingReaction::Then {
            fulfilled: branch(Some(Handler::Internal(object_id(99))), None),
            rejected: branch(Some(Handler::Internal(object_id(98))), None),
        },
    );
    assert_eq!(image.verify(Key::State(10)).unwrap(), Joined::Complete);
    assert_eq!(
        image.verify(Key::Reaction(10, 0)).unwrap(),
        Joined::Complete
    );
    verify_corrupt(&image, Key::Reaction(10, 1));
    assert_eq!(
        image.verify(Key::Reaction(10, 2)).unwrap(),
        Joined::NeedsInternalHandlers {
            promise: 10,
            index: 2,
            fulfilled: Some(InternalHandler {
                owner: object_id(99),
                home: 1,
                result: None
            }),
            rejected: Some(InternalHandler {
                owner: object_id(98),
                home: 1,
                result: None
            }),
        },
    );

    image
        .observe(&crate::vm::arrow_this_key(object_id(11)), &[0])
        .unwrap();
    verify_corrupt(&image, Key::Resolver(object_id(11)));
    verify_corrupt(&image, Key::Gate(1));
    verify_corrupt(&image, Key::Capability(3));
    let duplicate = image.observe_role(Role::Value {
        id: ValueId(3),
        value: None,
        callable: Callability::NonCallable,
    });
    assert_eq!(duplicate.unwrap_err().kind, StoreErrorKind::Corrupt);
    assert!(!image.values.contains_key(&3));
    assert_eq!(image.issued.get(&3), Some(&Key::Capability(3)));
}

#[test]
fn generic_capabilities_require_object_results_and_two_callable_values() {
    let mut image = state_fixture();
    header(&mut image, 21, Object::Ordinary);
    image
        .observe(
            &promise::value_key(ValueId(1)),
            &encode_value(&Value::Object(object_id(21))),
        )
        .unwrap();
    image
        .observe(
            &promise::value_key(ValueId(2)),
            &encode_value(&Value::Native(Native::Map)),
        )
        .unwrap();
    image
        .observe(&promise::value_key(ValueId(3)), &[1])
        .unwrap();
    for (id, result, resolve, reject) in [(4, 1, 2, 2), (5, 3, 2, 2), (6, 1, 1, 2)] {
        image
            .observe_role(Role::Capability {
                id: CapabilityId(id),
                links: Links::Generic {
                    result: ValueId(result),
                    resolve: CallableId(resolve),
                    reject: CallableId(reject),
                },
            })
            .unwrap();
    }
    assert_eq!(image.verify(Key::Capability(4)).unwrap(), Joined::Complete);
    verify_corrupt(&image, Key::Capability(5));
    verify_corrupt(&image, Key::Capability(6));
}

#[test]
fn stored_closure_home_is_verified_against_its_registered_global() {
    for (global, should_pass) in [(2u64, true), (1, false)] {
        let mut image = state_fixture();
        header(&mut image, 31, Object::MethodFunction);
        let owner = object_id(31);
        let closure = pigiron_closure_record::encode(&pigiron_closure_record::ClosureRecord {
            code: [4; 32],
            function: 1.try_into().unwrap(),
            compartment: 2,
            global: global.try_into().unwrap(),
            scopes: vec![],
        })
        .unwrap();
        image
            .observe(&crate::vm::closure_key(owner), &closure)
            .unwrap();
        image
            .observe(
                &promise::value_key(ValueId(1)),
                &encode_value(&Value::Object(owner)),
            )
            .unwrap();
        assert_eq!(image.verify_callable(1).is_ok(), should_pass);
    }
}

#[test]
fn a_suspended_result_requires_the_original_open_pair_and_pending_promise() {
    let mut image = state_fixture();
    promise(&mut image, 10, PromiseState::Pending { count: 0 });
    gate(&mut image, 1, ResolverGate::Open);
    resolver(&mut image, 11, 10, 1, false, 1);
    resolver(&mut image, 12, 10, 1, true, 1);
    image
        .observe_role(Role::Capability {
            id: CapabilityId(3),
            links: Links::Intrinsic {
                promise: PromiseId(10),
                resolve: object_id(11),
                reject: object_id(12),
            },
        })
        .unwrap();
    image.require_open_result(3, 1).unwrap();
    assert_eq!(
        image.require_open_result(3, 2).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    image.gates.get_mut(&1).unwrap().state = Some(ResolverGate::Used);
    assert_eq!(
        image.require_open_result(3, 1).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    image.gates.get_mut(&1).unwrap().state = Some(ResolverGate::Open);
    image
        .states
        .insert(10, PromiseState::Settled(Completion::Fulfill(ValueId(7))));
    assert_eq!(
        image.require_open_result(3, 1).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
}
