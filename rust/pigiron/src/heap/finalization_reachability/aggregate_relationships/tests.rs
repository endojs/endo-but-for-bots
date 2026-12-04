use super::*;
use crate::{
    heap::{encode_value, object_key, Native, Value},
    store::StoreErrorKind,
    vm::global_identity_key,
};

type Record = (PointKey, Vec<u8>);

fn id(n: u64) -> ObjectId {
    ObjectId::from_bytes(n.to_be_bytes())
}

fn header(owner: u64, object: Object) -> Record {
    (object_key(id(owner), 1), object.encode())
}

fn value(id: u64, value: Value) -> Record {
    (promise::value_key(ValueId(id)), encode_value(&value))
}

fn all(id: u64, count: u32, remaining: u32, open: bool) -> Record {
    (
        promise_aggregate::aggregate_key(id),
        [
            &1u64.to_be_bytes()[..],
            &2u64.to_be_bytes(),
            &count.to_be_bytes(),
            &remaining.to_be_bytes(),
            &[u8::from(open)],
        ]
        .concat(),
    )
}

fn all_element(owner: u64, aggregate: u64, index: u32) -> Record {
    (
        promise_aggregate::element_key(id(owner)),
        [
            &1u64.to_be_bytes()[..],
            &aggregate.to_be_bytes(),
            &index.to_be_bytes(),
        ]
        .concat(),
    )
}

fn all_slot(aggregate: u64, index: u32, callback: u64, filled: u64) -> Record {
    (
        promise_aggregate::slot_key(aggregate, index),
        [callback.to_be_bytes(), filled.to_be_bytes()].concat(),
    )
}

fn multi(id: u64, kind: Kind, phase: Phase, admitted: u32, armed: u32, remaining: u32) -> Record {
    (
        multiple::aggregate_key(id),
        [
            &[kind as u8][..],
            &1u64.to_be_bytes(),
            &1u64.to_be_bytes(),
            &2u64.to_be_bytes(),
            &2u64.to_be_bytes(),
            &admitted.to_be_bytes(),
            &armed.to_be_bytes(),
            &remaining.to_be_bytes(),
            &[phase as u8],
        ]
        .concat(),
    )
}

fn element(owner: u64, role: Role, aggregate: u64, index: u32) -> Record {
    (
        multiple::element_key(id(owner)),
        [
            &[role as u8][..],
            &1u64.to_be_bytes(),
            &aggregate.to_be_bytes(),
            &index.to_be_bytes(),
        ]
        .concat(),
    )
}

fn slot(aggregate: u64, index: u32, fulfill: u64, reject: u64, filled: u64) -> Record {
    (
        multiple::slot_key(aggregate, index),
        [
            fulfill.to_be_bytes(),
            reject.to_be_bytes(),
            filled.to_be_bytes(),
        ]
        .concat(),
    )
}

fn basis() -> Vec<Record> {
    vec![
        (
            PointKey {
                space: Space::Allocation,
                key: promise::ALLOCATION_KEY.to_vec(),
            },
            100u64.to_be_bytes().to_vec(),
        ),
        (compartment::compartment_key(1), id(10).to_bytes().to_vec()),
        (global_identity_key(id(10)), vec![1]),
        header(10, Object::Ordinary),
        header(11, Object::Ordinary),
        value(1, Value::Object(id(11))),
        value(2, Value::Native(Native::PromiseThen)),
        value(3, Value::Null),
        value(4, Value::Undefined),
    ]
}

#[derive(Default)]
struct Images {
    image: Image,
    authority: authority::Image,
    scheduler: promise_relationships::Image,
}

impl Images {
    fn observe(&mut self, key: &PointKey, value: &[u8]) {
        self.image.observe(key, value).unwrap();
        self.authority.observe(key, value).unwrap();
        self.scheduler.observe(key, value).unwrap();
    }

    fn next(&self, key: Option<Key>) -> Option<Key> {
        self.image.next_key(key)
    }

    fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        self.image.verify(key, &self.authority, &self.scheduler)
    }

    fn edges(&self) -> Result<Vec<(LocalNode, LocalNode)>, StoreError> {
        let mut after = None;
        let mut edges = Vec::new();
        while let Some(key) = self.next(after) {
            edges.extend(self.verify(key)?.edges());
            after = Some(key);
        }
        Ok(edges)
    }
}

fn images(records: impl IntoIterator<Item = Record>) -> Images {
    let mut images = Images::default();
    for (key, value) in records {
        images.observe(&key, &value);
    }
    images
}

fn assert_corrupt<T: core::fmt::Debug>(result: Result<T, StoreError>, message: &str) {
    let err = result.unwrap_err();
    assert_eq!(err.kind, StoreErrorKind::Corrupt, "{}", err.diagnostic);
    assert!(err.diagnostic.contains(message), "{}", err.diagnostic);
}

#[test]
fn all_checks_extent_remaining_resolver_and_both_callback_directions() {
    let records: Vec<_> = basis()
        .into_iter()
        .chain([
            // A caught abrupt completion leaves the Promise.all sentinel set.
            all(5, 2, 2, true),
            header(20, Object::Function),
            header(21, Object::Function),
            all_element(20, 5, 0),
            all_element(21, 5, 1),
            all_slot(5, 0, 20, 3),
            all_slot(5, 1, 21, 0),
        ])
        .collect();
    let verified = images(records.clone());
    assert_eq!(verified.next(None), Some(Key::Aggregate(5)));
    assert_eq!(
        verified.next(Some(Key::Aggregate(5))),
        Some(Key::Callback(id(20)))
    );
    let aggregate = LocalNode::PromiseAll(5);
    let edges = verified.edges().unwrap();
    for edge in [
        (aggregate, LocalNode::Compartment(1)),
        (aggregate, LocalNode::PromiseValue(2)),
        (aggregate, LocalNode::PromiseValue(3)),
        (LocalNode::Object(id(20)), aggregate),
        (LocalNode::Object(id(21)), aggregate),
    ] {
        assert!(edges.contains(&edge), "{edge:?}");
    }
    assert!(!edges.contains(&(aggregate, LocalNode::Object(id(20)))));
    for (replacement, reason) in [
        (all(5, 2, 3, true), "filled count"),
        (all(5, 3, 2, true), "slot extent"),
        (all_slot(5, 1, 20, 0), "different callback"),
        (all_element(21, 5, 0), "different callback"),
        (header(21, Object::Ordinary), "wrong"),
        (value(2, Value::Null), "not callable"),
        (value(3, Value::Object(id(99))), "missing object"),
        (
            value(5, Value::Null),
            "conflicting Promise scheduler identity",
        ),
    ] {
        let mut broken = records.clone();
        broken.retain(|(key, _)| *key != replacement.0);
        broken.push(replacement);
        assert_corrupt(images(broken).edges(), reason);
    }
    let mut hole = records.clone();
    hole.retain(|(key, _)| *key != promise_aggregate::slot_key(5, 0));
    hole.push(all_slot(5, 2, 20, 3));
    assert_corrupt(images(hole).edges(), "slot extent");
    let orphan = images(basis().into_iter().chain([all_slot(5, 0, 20, 3)]));
    assert_corrupt(orphan.edges(), "wrong Promise.all aggregate");
}

#[test]
fn all_settled_checks_snapshot_and_armed_roles_and_any_allows_an_abandoned_slot() {
    let all_settled: Vec<_> = basis()
        .into_iter()
        .chain([
            multi(5, Kind::AllSettled, Phase::Exhausted, 1, 1, 0),
            header(20, Object::PromiseCombinatorElement),
            header(21, Object::PromiseCombinatorElement),
            element(20, Role::Fulfill, 5, 0),
            element(21, Role::Reject, 5, 0),
            slot(5, 0, 20, 21, 1),
        ])
        .collect();
    let images_ok = images(all_settled.clone());
    assert!(images_ok
        .edges()
        .unwrap()
        .contains(&(LocalNode::PromiseCombinator(5), LocalNode::PromiseValue(1))));
    for (replacement, reason) in [
        (slot(5, 0, 0, 21, 1), "different callback"),
        (slot(5, 0, 20, 21, 3), "snapshot object"),
        (slot(5, 0, 20, 21, 0), "filled count"),
        (element(21, Role::AnyReject, 5, 0), "callback coordinates"),
        (header(21, Object::Function), "wrong"),
    ] {
        let mut broken = all_settled.clone();
        broken.retain(|(key, _)| *key != replacement.0);
        broken.push(replacement);
        assert_corrupt(images(broken).edges(), reason);
    }
    let mut header_only = basis();
    header_only.push(header(20, Object::PromiseCombinatorElement));
    assert_corrupt(
        images(header_only).edges(),
        "missing Promise aggregate callback companion",
    );
    let mut no_fulfill = all_settled;
    no_fulfill.retain(|(key, _)| *key != multiple::slot_key(5, 0));
    no_fulfill.push(slot(5, 0, 0, 21, 1));
    assert_corrupt(
        images(no_fulfill).verify(Key::Slot(Family::Multiple, 5, 0)),
        "callback roles",
    );

    let pending: Vec<_> = basis()
        .into_iter()
        .chain([
            multi(5, Kind::Any, Phase::Abandoned, 2, 1, 1),
            header(20, Object::PromiseCombinatorElement),
            element(20, Role::AnyReject, 5, 0),
            slot(5, 0, 0, 20, 3),
            slot(5, 1, 0, 0, 0),
        ])
        .collect();
    assert!(images(pending.clone()).edges().is_ok());
    let mut broken = pending;
    broken.retain(|(key, _)| *key != multiple::slot_key(5, 1));
    broken.push(slot(5, 1, 0, 20, 0));
    assert_corrupt(images(broken).edges(), "unarmed");

    let (enumerating, body) = multi(6, Kind::Any, Phase::Enumerating, 0, 0, 1);
    assert_corrupt(Image::default().observe(&enumerating, &body), "enumerating");
}

#[test]
fn executor_keeps_invalid_guest_arguments_and_detects_conflicting_types() {
    let owner = id(20);
    let key = promise_aggregate::executor_key(owner);
    let executor = |id: u64| {
        (
            key.clone(),
            [1u64.to_be_bytes(), id.to_be_bytes(), [0; 8]].concat(),
        )
    };
    let state: Vec<_> = basis()
        .into_iter()
        .chain([header(20, Object::Function), executor(3)])
        .collect();
    let mut good = images(state.clone());
    assert!(good
        .edges()
        .unwrap()
        .contains(&(LocalNode::Object(owner), LocalNode::PromiseValue(3))));
    let rival = all_element(20, 5, 0);
    assert_corrupt(good.image.observe(&rival.0, &rival.1), "conflicting");
    assert!(good.edges().is_ok());
    let mut undefined = state.clone();
    undefined.retain(|(observed, _)| *observed != key);
    undefined.push(executor(4));
    assert_corrupt(
        images(undefined).edges(),
        "undefined Promise executor capture",
    );
    let mut branded = state;
    branded.push((object_key(owner, compartment::CONSTRUCTOR), vec![1]));
    assert_corrupt(
        images(branded).edges(),
        "conflicting Promise aggregate callback brand",
    );

    let mut image = Image::default();
    for tag in [
        crate::heap::async_from_sync::OBJECT_TAG,
        crate::heap::async_generators::HANDLER_TAG,
    ] {
        assert!(!image.observe(&object_key(owner, 1), &[tag]).unwrap());
    }
    let (record, bytes) = all(5, 0, 0, false);
    image.observe(&record, &bytes).unwrap();
    let (record, bytes) = multi(5, Kind::Any, Phase::Exhausted, 0, 0, 0);
    assert_corrupt(
        image.observe(&record, &bytes),
        "duplicate Promise aggregate identity",
    );
}

#[test]
fn real_guest_joins_all_all_settled_and_any_with_pending_and_filled_inputs() {
    use crate::{
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{
            finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
            MemoryStore, Store,
        },
        vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        globalThis.pending = new Promise(() => {});
        globalThis.all = Promise.all([pending, Promise.resolve({})]);
        globalThis.settled = Promise.allSettled([pending, Promise.reject({})]);
        globalThis.any = Promise.any([pending, Promise.reject(Symbol())]);
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let inventory = group.finalization_inventory().unwrap();
    let mut images = Images::default();
    let mut after = None;
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                images.observe(cursor.key(), &value);
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("expected inventory advance"),
        }
    }
    let edges = images.edges().unwrap();
    let mut aggregate_homes = 0;
    let mut filled = 0;
    let mut referenced = 0;
    for (from, to) in edges {
        match (from, to) {
            (
                LocalNode::PromiseAll(_) | LocalNode::PromiseCombinator(_),
                LocalNode::Compartment(1),
            ) => aggregate_homes += 1,
            (
                LocalNode::PromiseAll(_) | LocalNode::PromiseCombinator(_),
                LocalNode::PromiseValue(_),
            ) => filled += 1,
            (LocalNode::Object(_), LocalNode::PromiseAll(_) | LocalNode::PromiseCombinator(_)) => {
                referenced += 1
            }
            _ => {}
        }
    }
    assert_eq!(aggregate_homes, 3);
    // Each header captures its resolver(s), and each aggregate has a filled slot.
    assert_eq!(filled, 10);
    assert_eq!(referenced, 8);
}
