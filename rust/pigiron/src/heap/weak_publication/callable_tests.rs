use super::*;
use crate::{
    heap::{bound_function, promise, Heap, ObjectKind},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        Change, MemoryStore, NextHead, Publication, Store, StoreErrorKind, StoreGroup,
        WEAK_COLLECTIONS_FORMAT,
    },
    vm::{
        closures::{arrow_this_key, closure_key},
        compartment_global, create_weak_collections_compartment,
    },
};
use pigiron_closure_record::ClosureRecord;
use pigiron_promise_jobs::{
    CompartmentId, Completion, ContinuationId, PromiseState, Reaction, ReactionAction,
    ReactionBranch, ValueId,
};

fn exercise(store: &impl Store) {
    for case in [
        "missing bound receiver",
        "missing bound argument",
        "dangling bound argument",
        "missing plain closure",
        "malformed plain closure",
        "dangling scope binding",
        "missing continuation",
        "missing pending state",
        "missing reaction",
        "missing settled value",
        "dangling settled value",
        "valid lexical closure",
    ] {
        let mut group = store.begin(None).unwrap();
        create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        let profile = ScriptProfile::WeakCollections67;
        let artifact = compile_artifact_for_profile(
            "{ const captured = true; const fn = () => captured; }",
            profile,
        )
        .unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let weak = heap.allocate(ObjectKind::WeakMap).unwrap();
        let key = heap.allocate(ObjectKind::Ordinary).unwrap();
        let scope = heap.allocate(ObjectKind::Ordinary).unwrap();
        let pending = heap.allocate_promise().unwrap();
        let settled = heap.allocate_promise().unwrap();
        let plain = heap.allocate_guest_function(false).unwrap();
        let bound = heap
            .allocate_bound_function(
                false,
                &Value::Null,
                0.0,
                &[],
                &Value::Native(Native::Map),
                &Value::Object(key),
                &[Value::Object(key)],
            )
            .unwrap();
        let value = ValueId(heap.allocate_promise_identity().unwrap().unwrap());
        heap.write_promise_value(value, &Value::Object(bound))
            .unwrap();
        heap.write_promise_state(settled, PromiseState::Settled(Completion::Fulfill(value)))
            .unwrap();
        let weak_key = heap.weak_key(&Value::Object(key)).unwrap().unwrap();
        let endpoint = match case {
            "missing plain closure"
            | "malformed plain closure"
            | "dangling scope binding"
            | "valid lexical closure" => plain,
            "missing bound receiver" | "missing bound argument" | "dangling bound argument" => {
                bound
            }
            "missing pending state" | "missing reaction" | "missing continuation" => {
                ObjectId::from_bytes(pending.0.to_be_bytes())
            }
            _ => ObjectId::from_bytes(settled.0.to_be_bytes()),
        };
        heap.weak_set(weak, &weak_key, &Value::Object(endpoint))
            .unwrap();
        if case == "valid lexical closure" {
            let second_key = heap.allocate(ObjectKind::Ordinary).unwrap();
            let second_key = heap.weak_key(&Value::Object(second_key)).unwrap().unwrap();
            let settled = ObjectId::from_bytes(settled.0.to_be_bytes());
            heap.weak_set(weak, &second_key, &Value::Object(settled))
                .unwrap();
        }
        let state = |id| PointKey {
            space: Space::Execution,
            key: pigiron_promise_codec::promise_state_key(id).to_vec(),
        };
        let missing = ObjectId::from_bytes(u64::MAX.to_be_bytes());
        let closure = ClosureRecord {
            code: artifact.identity(),
            function: core::num::NonZeroU32::new(1).unwrap(),
            compartment: 1,
            global: global.nonzero().unwrap(),
            scopes: vec![scope.nonzero().unwrap()],
        };
        let closure_point = Change::Put(
            closure_key(plain),
            pigiron_closure_record::encode(&closure).unwrap(),
        );
        let changes = match case {
            "missing bound receiver" => vec![Change::Delete(bound_function::bound_capture_key(
                bound, None,
            ))],
            "missing bound argument" => vec![Change::Delete(bound_function::bound_capture_key(
                bound,
                Some(0),
            ))],
            "dangling bound argument" => vec![Change::Put(
                bound_function::bound_capture_key(bound, Some(0)),
                super::super::encode_value(&Value::Object(missing)),
            )],
            "missing plain closure" => vec![closure_point, Change::Delete(closure_key(plain))],
            "dangling scope binding" | "valid lexical closure" => {
                let binding = PointKey {
                    space: Space::Execution,
                    key: [b"script-scope/".as_slice(), &scope.to_bytes(), b"captured"].concat(),
                };
                let value = if case == "dangling scope binding" {
                    missing
                } else {
                    plain
                };
                let record = [vec![2], super::super::encode_value(&Value::Object(value))].concat();
                vec![
                    closure_point,
                    Change::Put(arrow_this_key(plain), vec![0]),
                    Change::Put(binding, record),
                ]
            }
            "malformed plain closure" => vec![Change::Put(closure_key(plain), vec![0])],
            "missing pending state" => vec![Change::Delete(state(pending))],
            "missing reaction" => {
                heap.write_promise_state(pending, PromiseState::Pending { count: 1 })
                    .unwrap();
                vec![]
            }
            "missing continuation" => {
                let continuation =
                    ContinuationId(heap.allocate_promise_identity().unwrap().unwrap());
                let branch = ReactionBranch {
                    compartment: CompartmentId(1),
                    action: ReactionAction::Resume(continuation),
                };
                heap.retain_promise_reaction(
                    pending,
                    PromiseState::Pending { count: 1 },
                    0,
                    Reaction {
                        on_fulfilled: branch,
                        on_rejected: branch,
                    },
                )
                .unwrap();
                vec![]
            }
            "missing settled value" => vec![Change::Delete(promise::value_key(value))],
            "dangling settled value" => vec![Change::Put(
                promise::value_key(value),
                super::super::encode_value(&Value::Object(missing)),
            )],
            _ => vec![],
        };
        group.stage(&changes, &[]).unwrap();
        group.finish_delivery().unwrap();
        let result = group.commit(
            NextHead {
                revision: case.into(),
                format_version: WEAK_COLLECTIONS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        );
        if case == "valid lexical closure" {
            assert!(matches!(result, Publication::Committed(_)), "{result:?}");
        } else {
            assert!(
                matches!(&result, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt),
                "{case}: {result:?}",
            );
            assert!(store.snapshot().unwrap().is_none());
        }
    }
}

#[test]
fn memory_weak_publication_checks_callable_companions() {
    exercise(&MemoryStore::new());
}

#[test]
fn cleanup_publication_checks_clean_callable_target_and_scope_brands() {
    use crate::heap::{encode_value, object_key, OBJECT_ALLOCATION_KEY};

    let target = ObjectId::from_bytes(1u64.to_be_bytes());
    let bound = ObjectId::from_bytes(2u64.to_be_bytes());
    let allocation = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    for profile in [
        ScriptProfile::WeakCollections67,
        ScriptProfile::FinalizationRegistry68,
        ScriptProfile::FinalizationRegistry69,
    ] {
        for object in [Object::Ordinary, Object::Function] {
            let points = BTreeMap::from([
                (allocation.clone(), 2u64.to_be_bytes().to_vec()),
                (object_key(target, 1), object.encode()),
                (bound_function::header_key(bound), vec![0; 8]),
                (
                    bound_function::point(bound, bound_function::TARGET, None),
                    encode_value(&Value::Object(target)),
                ),
                (
                    bound_function::bound_capture_key(bound, None),
                    encode_value(&Value::Undefined),
                ),
            ]);
            let mut proof = Proof {
                profile,
                read: |key: &PointKey, max| {
                    assert!(points.get(key).is_none_or(|bytes| bytes.len() <= max));
                    Ok(points.get(key).cloned())
                },
                length: |key: &PointKey| Ok(points.get(key).map(Vec::len)),
                dirty_objects: BTreeSet::new(),
                dirty_symbols: BTreeSet::new(),
                dirty_closures: BTreeSet::new(),
                scope_bindings: BTreeMap::new(),
                promise_frontier: None,
                staged_execution: Default::default(),
                edges: BTreeMap::new(),
                collection_cursors: BTreeMap::new(),
                scalar_companions: BTreeMap::new(),
                programs: BTreeMap::new(),
                grants: BTreeSet::new(),
                headers: BTreeMap::new(),
                symbols: BTreeMap::new(),
                checked: BTreeSet::new(),
                pending: Vec::new(),
                object_frontier: None,
                symbol_frontier: None,
            };
            let result = proof.finalization_callback_companions(
                bound,
                Object::BoundFunction {
                    constructible: false,
                },
            );
            let strict = profile != ScriptProfile::WeakCollections67;
            if strict && matches!(object, Object::Ordinary) {
                assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
            } else {
                result.unwrap();
            }
            let result = proof.closure_scope(target);
            if strict && matches!(object, Object::Function) {
                assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
            } else {
                result.unwrap();
            }
        }
    }
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_weak_publication_checks_callable_companions() {
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "pigiron-weak-callable-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    let _cleanup = Cleanup(path.clone());
    exercise(&crate::sqlite::SqliteStore::open_weak_collections(path.join("test.sqlite")).unwrap());
}
