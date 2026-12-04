use pigiron_promise_jobs::JobQueue;

use super::*;
use crate::{
    heap::{encode_value, Heap},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreGroup,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

fn point(key: impl Into<Vec<u8>>) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: key.into(),
    }
}

fn prefixed(prefix: &[u8], id: u64) -> PointKey {
    point([prefix, &id.to_be_bytes()].concat())
}

fn property(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> Value {
    let key: Vec<_> = name.encode_utf16().collect();
    Heap::new(group).get_property(global, &key).unwrap()
}

fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = property(group, global, name) else {
        panic!("expected object {name}");
    };
    id
}

fn promise(object: ObjectId) -> PromiseId {
    PromiseId(u64::from_be_bytes(object.to_bytes()))
}

#[test]
fn guest_promise_inventory_preserves_scheduler_identity_and_both_reaction_roles() {
    const HOME: u64 = 0;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, HOME, &[]).unwrap();
    let source = r#"
        globalThis.pending = new Promise(function (resolve, reject) {
            globalThis.pendingResolve = resolve;
            globalThis.pendingReject = reject;
        });
        globalThis.handler = function (value) { return value; };
        globalThis.next = pending.then(handler);
        async function wait() { return await pending; }
        wait();
        globalThis.payload = {};
        globalThis.done = Promise.resolve(payload);
        globalThis.reason = Symbol();
        globalThis.rejected = Promise.reject(reason);
        done.then(handler);
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, HOME, &artifact, PROFILE).unwrap();
    let outcome = run_delivery(&mut group, HOME, source, 100_000).unwrap();
    assert!(
        matches!(outcome, DeliveryProgress::Quiescent { .. }),
        "{outcome:?}"
    );
    let global = compartment_global(&mut group, HOME).unwrap().unwrap();
    let pending = promise(object(&mut group, global, "pending"));
    let next = promise(object(&mut group, global, "next"));
    let done = promise(object(&mut group, global, "done"));
    let rejected = promise(object(&mut group, global, "rejected"));
    let handler = object(&mut group, global, "handler");
    let pending_resolve = object(&mut group, global, "pendingResolve");
    let pending_reject = object(&mut group, global, "pendingReject");
    let payload = object(&mut group, global, "payload");
    let Value::DynamicSymbol(reason) = property(&mut group, global, "reason") else {
        panic!("expected a guest rejection Symbol");
    };

    let inventory = group.finalization_inventory().unwrap();
    let mut after = None;
    let mut roles = Vec::new();
    loop {
        let step = inventory.next_point(
            after.as_ref(),
            Budget {
                record_operations: 32,
                logical_bytes: 1_048_640,
            },
        );
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                if let Some(role) = decode_point(cursor.key(), &value).unwrap() {
                    roles.push(role);
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest fixture must fit inventory allowance"),
        }
    }

    assert!(roles.contains(&Role::State {
        promise: pending,
        state: PromiseState::Pending { count: 2 }
    }));
    assert!(roles.iter().any(|role| matches!(
        role, Role::Queue { head } if *head > 0
    )));
    assert!(roles.iter().any(|role| matches!(
        role,
        Role::ScriptAssociation { association, .. }
            if association.code == artifact.identity() && association.compartment == CompartmentId(HOME)
    )));
    let resolver = |id| {
        roles
            .iter()
            .find_map(|role| match role {
                Role::Resolver { owner, slots } if *owner == id => Some(*slots),
                _ => None,
            })
            .unwrap()
    };
    let resolve = resolver(pending_resolve);
    let reject = resolver(pending_reject);
    assert_eq!(resolve.promise, pending);
    assert_eq!(reject.promise, pending);
    assert_eq!(resolve.gate, reject.gate);
    assert_eq!(resolve.home, CompartmentId(HOME));
    assert_eq!(reject.home, CompartmentId(HOME));
    assert_ne!(resolve.kind, reject.kind);
    assert!(roles.contains(&Role::Gate {
        id: resolve.gate,
        state: ResolverGate::Open
    }));
    assert!(roles.iter().any(|role| matches!(
        role,
        Role::Gate {
            state: ResolverGate::Used,
            ..
        }
    )));

    let branch = roles
        .iter()
        .find_map(|role| match role {
            Role::Reaction {
                promise,
                index: 0,
                reaction:
                    PendingReaction::Then {
                        fulfilled,
                        rejected,
                    },
            } if *promise == pending => {
                assert_eq!(fulfilled.home, CompartmentId(HOME));
                assert_eq!(rejected.home, CompartmentId(HOME));
                assert_eq!(rejected.handler, None);
                assert_eq!(rejected.result, fulfilled.result);
                Some(*fulfilled)
            }
            _ => None,
        })
        .expect("stored ordinary reaction");
    let Some(Handler::Stored(callable)) = branch.handler else {
        panic!("expected a callable cell, not an internal handler");
    };
    assert!(roles.contains(&Role::Value {
        id: ValueId(callable.0),
        value: Some(Identity::Object(handler)),
        callable: Callability::ObjectHeaderRequired,
    }));
    assert!(roles.iter().any(|role| matches!(
        role, Role::Capability {id, links: Links::Intrinsic {promise, ..}}
            if Some(*id) == branch.result && *promise == next
    )));
    assert!(roles.iter().any(|role| matches!(
        role, Role::Reaction {promise, index: 1, reaction: PendingReaction::Resume {home, continuation}}
            if *promise == pending && *home == CompartmentId(HOME) && continuation.0 != 0
    )));
    for (promise, expected) in [
        (done, Identity::Object(payload)),
        (rejected, Identity::DynamicSymbol(reason)),
    ] {
        let result = roles
            .iter()
            .find_map(|role| match role {
                Role::State {
                    promise: owner,
                    state: PromiseState::Settled(completion),
                } if *owner == promise => Some(*completion),
                _ => None,
            })
            .expect("settled guest Promise");
        let (value_id, callable) = if promise == done {
            let Completion::Fulfill(id) = result else {
                panic!("expected fulfillment")
            };
            (id, Callability::ObjectHeaderRequired)
        } else {
            let Completion::Reject(id) = result else {
                panic!("expected rejection")
            };
            (id, Callability::NonCallable)
        };
        assert!(roles.contains(&Role::Value {
            id: value_id,
            value: Some(expected),
            callable
        }));
    }
}

fn then(handler: Option<CallableId>, result: u64) -> ReactionBranch {
    ReactionBranch {
        compartment: CompartmentId(0),
        action: ReactionAction::Then {
            handler,
            result: CapabilityId(result),
        },
    }
}

fn encoded_reaction(fulfilled: ReactionBranch, rejected: ReactionBranch) -> Vec<u8> {
    codec::encode_reaction(Reaction {
        on_fulfilled: fulfilled,
        on_rejected: rejected,
    })
    .as_slice()
    .to_vec()
}

#[test]
fn local_roles_accept_unsigned_queue_heads_and_distinguish_internal_and_generic_links() {
    let queue = point(codec::job_queue_key());
    for head in [0, 1, u64::MAX] {
        assert_eq!(
            decode_point(
                &queue,
                codec::encode_job_queue(JobQueue { head, count: 0 }).as_slice()
            )
            .unwrap(),
            Some(Role::Queue { head })
        );
    }
    let internal = |word| {
        then(
            Some(CallableId(async_from_sync::INTERNAL_CALLABLE_BIT | word)),
            0,
        )
    };
    let record = encoded_reaction(internal(2), internal(3));
    let key = point(codec::reaction_key(PromiseId(1), 0));
    let Some(Role::Reaction {
        reaction: PendingReaction::Then {
            fulfilled,
            rejected,
        },
        ..
    }) = decode_point(&key, &record).unwrap()
    else {
        panic!("expected internal reaction")
    };
    assert_eq!(
        fulfilled.handler,
        Some(Handler::Internal(ObjectId::from_bytes(2u64.to_be_bytes())))
    );
    assert_eq!(
        rejected.handler,
        Some(Handler::Internal(ObjectId::from_bytes(3u64.to_be_bytes())))
    );
    assert_eq!(fulfilled.result, None);
    assert_eq!(rejected.result, None);

    let fields = [
        1u8, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 4,
    ];
    assert_eq!(
        decode_point(&prefixed(CAPABILITY_PREFIX, 1), &fields).unwrap(),
        Some(Role::Capability {
            id: CapabilityId(1),
            links: Links::Generic {
                result: ValueId(2),
                resolve: CallableId(3),
                reject: CallableId(4)
            }
        })
    );
}

#[test]
fn malformed_scheduler_points_are_distinct_from_unowned_families() {
    use crate::store::StoreErrorKind;

    let resume = ReactionBranch {
        compartment: CompartmentId(0),
        action: ReactionAction::Resume(ContinuationId(1)),
    };
    let reaction_key = point(codec::reaction_key(PromiseId(1), 0));
    let queue_key = codec::job_queue_key();
    let cases = [
        (
            point(queue_key),
            codec::encode_job_queue(JobQueue {
                head: u64::MAX,
                count: 1,
            })
            .as_slice()
            .to_vec(),
        ),
        (point([queue_key.as_slice(), &[0]].concat()), vec![0; 16]),
        (point(codec::job_key(0)), vec![]),
        (point(b"promise/\xff"), vec![]),
        (point(codec::promise_state_key(PromiseId(0))), vec![0; 9]),
        (
            point(codec::promise_state_key(PromiseId(1))),
            codec::encode_promise_state(PromiseState::Pending {
                count: MAX_PROMISE_REACTIONS + 1,
            })
            .as_slice()
            .to_vec(),
        ),
        (
            point(codec::promise_state_key(PromiseId(1))),
            codec::encode_promise_state(PromiseState::Settled(Completion::Fulfill(ValueId(0))))
                .as_slice()
                .to_vec(),
        ),
        (
            point(codec::resolver_gate_key(ResolverGateId(1))),
            vec![0, 0],
        ),
        (
            point(codec::reaction_key(PromiseId(1), MAX_PROMISE_REACTIONS)),
            encoded_reaction(then(None, 2), then(None, 2)),
        ),
        (
            reaction_key.clone(),
            encoded_reaction(resume, then(None, 2)),
        ),
        (
            reaction_key.clone(),
            encoded_reaction(then(None, 2), then(None, 3)),
        ),
        (
            reaction_key.clone(),
            encoded_reaction(then(Some(CallableId(0)), 2), then(None, 2)),
        ),
        (
            reaction_key.clone(),
            encoded_reaction(
                then(Some(CallableId(async_from_sync::INTERNAL_CALLABLE_BIT)), 0),
                then(
                    Some(CallableId(async_from_sync::INTERNAL_CALLABLE_BIT | 3)),
                    0,
                ),
            ),
        ),
        (reaction_key, encoded_reaction(then(None, 0), then(None, 0))),
        (prefixed(VALUE_PREFIX, 0), encode_value(&Value::Undefined)),
        (prefixed(VALUE_PREFIX, 1), vec![5; MAX_VALUE_BYTES + 1]),
        (prefixed(RESOLVER_PREFIX, 1), vec![0; 25]),
        (prefixed(CAPABILITY_PREFIX, 1), vec![0; 24]),
        (prefixed(SCRIPT_PREFIX, 1), vec![0; 41]),
    ];
    for (key, bytes) in cases {
        assert_eq!(
            decode_point(&key, &bytes).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    assert_eq!(
        decode_point(&point(b"script-generator-frame/"), &[]).unwrap(),
        None
    );
    let mut queue_in_heap = point(queue_key);
    queue_in_heap.space = Space::Heap;
    assert_eq!(decode_point(&queue_in_heap, &[]).unwrap(), None);
}
