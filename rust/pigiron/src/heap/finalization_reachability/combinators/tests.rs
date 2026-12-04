use super::super::PROFILE;
use super::*;
use crate::{
    heap::{object_key, Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        memory::MemoryGroup,
        Change, MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};
use promise_combinators::{Kind, Role as ElementRole};

fn object(id: u64) -> ObjectId {
    ObjectId::read(&id.to_be_bytes()).unwrap()
}

fn execute(group: &mut MemoryGroup<'_>, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    let result = run_delivery(group, 1, source, 500_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
}

fn roles(group: &MemoryGroup<'_>) -> Vec<Role> {
    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 64,
        logical_bytes: 1 << 20,
    };
    let mut cursor = None;
    let mut roles = Vec::new();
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
                roles.extend(decode_point(next.key(), &value).unwrap());
                cursor = Some(next);
            }
            InventoryResult::Exhausted => return roles,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }
}

#[test]
fn guest_all_all_settled_and_any_keep_distinct_slot_and_callback_roles() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    execute(
        &mut group,
        r#"
            let settle;
            const pending = new Promise(resolve => { settle = resolve; });
            globalThis.all = Promise.all([pending, Promise.resolve(9)]);
            globalThis.settled = Promise.allSettled([pending, Promise.resolve(17)]);
            globalThis.any = Promise.any([pending, Promise.reject(8)]);
            class CustomPromise extends Promise {}
            globalThis.generic = CustomPromise.resolve(11);
        "#,
    );
    let initial = roles(&group);
    let all = initial
        .iter()
        .find_map(|role| match role {
            Role::AllAggregate {
                id,
                home: CompartmentId(1),
                count: 2,
                remaining: 1,
                open: false,
                ..
            } => Some(*id),
            _ => None,
        })
        .unwrap();
    let mut all_indexes = Vec::new();
    for role in &initial {
        if let Role::AllSlot {
            aggregate,
            index,
            callback,
            value,
        } = *role
        {
            assert_eq!(aggregate, all);
            all_indexes.push(index);
            assert_eq!(value.is_some(), index == 1);
            assert!(initial.contains(&Role::AllElement {
                owner: callback,
                home: CompartmentId(1),
                aggregate,
                index,
            }));
        }
    }
    assert_eq!(all_indexes, [0, 1]);

    let mut modern = Vec::new();
    for role in &initial {
        let Role::Aggregate { id, state } = *role else {
            continue;
        };
        assert_ne!(id, all);
        assert_eq!((state.admitted, state.armed, state.remaining), (2, 2, 1));
        assert_eq!(state.home, CompartmentId(1));
        assert_eq!(state.phase, Phase::Exhausted);
        modern.push(state.kind);
        let mut indexes = Vec::new();
        for role in &initial {
            let Role::Slot {
                aggregate,
                index,
                slot,
            } = *role
            else {
                continue;
            };
            if aggregate != id {
                continue;
            }
            indexes.push(index);
            assert_eq!(slot.filled.is_some(), index == 1);
            assert_eq!(slot.fulfill.is_some(), state.kind == Kind::AllSettled);
            let reject = match state.kind {
                Kind::AllSettled => ElementRole::Reject,
                Kind::Any => ElementRole::AnyReject,
            };
            assert!(initial.contains(&Role::Element {
                owner: slot.reject.unwrap(),
                element: Element {
                    role: reject,
                    home: state.home,
                    aggregate,
                    index
                },
            }));
            if let Some(owner) = slot.fulfill {
                assert!(initial.contains(&Role::Element {
                    owner,
                    element: Element {
                        role: ElementRole::Fulfill,
                        home: state.home,
                        aggregate,
                        index
                    },
                }));
            }
        }
        assert_eq!(indexes, [0, 1]);
    }
    assert_eq!(modern, [Kind::AllSettled, Kind::Any]);
    assert!(initial.iter().any(|role| matches!(
        role,
        Role::Executor {
            home: CompartmentId(1),
            resolve: Some(_),
            reject: Some(_),
            ..
        }
    )));

    execute(&mut group, "settle(23);");
    let settled = roles(&group);
    assert!(settled
        .iter()
        .any(|role| matches!(role, Role::AllAggregate {
        id, remaining: 0, open: false, ..
    } if *id == all)));
    assert!(settled.iter().any(|role| matches!(
        role,
        Role::Slot {
            index: 0,
            slot: Slot {
                filled: Some(_),
                ..
            },
            ..
        }
    )));
}

#[test]
fn guest_abandoned_combinator_preserves_an_unarmed_slot() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    execute(
        &mut group,
        r#"
            class BrokenPromise extends Promise {
                static resolve() { throw 7; }
            }
            globalThis.abandoned = BrokenPromise.allSettled([0]);
        "#,
    );
    let records = roles(&group);
    let [Role::Aggregate { id, state }] = records
        .iter()
        .filter(|role| matches!(role, Role::Aggregate { .. }))
        .copied()
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one abandoned aggregate");
    };
    assert_eq!(state.kind, Kind::AllSettled);
    assert_eq!(state.phase, Phase::Abandoned);
    assert_eq!((state.admitted, state.armed, state.remaining), (1, 0, 1));
    assert!(records.contains(&Role::Slot {
        aggregate: id,
        index: 0,
        slot: Slot::default(),
    }));
}

#[test]
fn guest_await_return_persists_two_branded_drain_handlers_until_the_job_runs() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    execute(
        &mut group,
        r#"
            let settle;
            const pending = new Promise(resolve => { settle = resolve; });
            async function* never() { yield 1; }
            globalThis.generator = never();
            generator.return(pending);
        "#,
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let Value::Object(expected_generator) = Heap::new(&mut group)
        .get_property(global, &"generator".encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("expected async generator");
    };
    let before = roles(&group);
    let [Role::Drain {
        token,
        generator,
        head,
        home,
        reaction,
        fulfilled,
        rejected,
    }] = before
        .iter()
        .filter(|role| matches!(role, Role::Drain { .. }))
        .copied()
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one pending drain");
    };
    assert_eq!(generator, expected_generator);
    assert_eq!(home, CompartmentId(1));
    assert_eq!(head, 1);
    assert_eq!(reaction.index, 0);
    assert_ne!(fulfilled, rejected);
    for (owner, fulfilled) in [(fulfilled, true), (rejected, false)] {
        assert!(before.contains(&Role::DrainHandlerHeader { owner }));
        assert!(before.contains(&Role::DrainHandler {
            owner,
            token,
            head,
            home,
            reaction,
            fulfilled
        }));
    }
    execute(&mut group, "settle(4);");
    assert!(!roles(&group).iter().any(|role| matches!(
        role,
        Role::Drain { .. } | Role::DrainHandler { .. } | Role::DrainHandlerHeader { .. }
    )));
}

#[test]
fn invalid_record_widths_flags_addresses_and_runnable_drains_are_corrupt() {
    let mut enumerating = [0u8; 46];
    enumerating[16] = 4;
    enumerating[24] = 5;
    enumerating[32] = 6;
    enumerating[44] = 1;
    let mut repeated = [0u8; 24];
    repeated[7] = 2;
    repeated[15] = 2;
    let mut missing_reject = [0u8; 24];
    missing_reject[23] = 3;
    let Change::Put(runnable_drain, drain) = async_generators::Drain {
        generator: object(1),
        head: 1,
        home: CompartmentId(1),
        owner: Owner::Job(u64::MAX),
        fulfilled: 2,
        rejected: 0,
    }
    .change(4) else {
        unreachable!()
    };
    let Change::Put(runnable_handler, handler) = async_generators::Handler {
        fulfilled: true,
        token: 4,
        head: 1,
        home: CompartmentId(1),
        owner: Owner::Job(u64::MAX),
    }
    .change(2) else {
        unreachable!()
    };

    let mut misplaced = promise_aggregate::aggregate_key(1);
    misplaced.space = Space::Root;
    for (key, record) in [
        (promise_aggregate::executor_key(object(1)), vec![0; 23]),
        (promise_aggregate::aggregate_key(0), vec![0; 25]),
        (promise_aggregate::element_key(object(1)), vec![0; 20]),
        (
            promise_aggregate::slot_key(1, MAX_AGGREGATE_ELEMENTS),
            vec![0; 16],
        ),
        (promise_combinators::aggregate_key(1), enumerating.to_vec()),
        (promise_combinators::element_key(object(1)), vec![3; 21]),
        (promise_combinators::slot_key(1, 0), repeated.to_vec()),
        (promise_combinators::slot_key(1, 0), missing_reject.to_vec()),
        (
            promise_combinators::slot_key(1, MAX_AGGREGATE_ELEMENTS),
            vec![0; 24],
        ),
        (
            object_key(object(INTERNAL_CALLABLE_BIT), 1),
            vec![async_generators::HANDLER_TAG],
        ),
        (
            object_key(object(1), 1),
            vec![async_generators::HANDLER_TAG, 0],
        ),
        (runnable_drain, drain),
        (runnable_handler, handler),
    ] {
        assert_eq!(
            decode_point(&key, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    assert_eq!(decode_point(&misplaced, &[0; 25]).unwrap(), None);
    misplaced.space = Space::Code;
    assert_eq!(decode_point(&misplaced, &[0; 25]).unwrap(), None);
    assert_eq!(decode_point(&object_key(object(1), 1), &[1]).unwrap(), None);
}
