use super::*;
use crate::{
    heap::{arrow_new_target, derived, encode_value, method_home},
    store::StoreErrorKind,
    vm::{arrow_this_key, closure_key, scoped_key},
};

fn object_id(id: u64) -> ObjectId {
    ObjectId::read(&id.to_be_bytes()).unwrap()
}

#[test]
fn malformed_capture_addresses_and_payloads_are_corrupt() {
    let owner = object_id(4);
    let scope = object_id(3);
    let object = encode_value(&Value::Object(owner));
    let closure = pigiron_closure_record::encode(&pigiron_closure_record::ClosureRecord {
        code: [1; 32],
        function: 1.try_into().unwrap(),
        compartment: 1,
        global: object_id(1).nonzero().unwrap(),
        scopes: vec![scope.nonzero().unwrap(); 2],
    })
    .unwrap();
    for (key, record) in [
        (closure_key(owner), closure),
        (scoped_key(scope, ""), vec![0]),
        (scoped_key(scope, "not/a/name"), vec![0]),
        (scoped_key(scope, "valid"), vec![2]),
        (
            method_home::method_home_key(owner),
            owner.to_bytes().to_vec(),
        ),
        (arrow_this_key(owner), vec![5, 1]),
        (arrow_new_target::arrow_new_target_key(owner), vec![1]),
        (derived::derived_arrow_key(owner), owner.to_bytes().to_vec()),
        (
            bound_function::point(owner, bound_function::TARGET, None),
            object,
        ),
        (
            bound_function::point(owner, bound_function::TARGET, None),
            vec![7, 14],
        ),
        (
            bound_function::point(
                owner,
                bound_function::ARGUMENT,
                Some(bound_function::MAX_BOUND_ARGUMENTS),
            ),
            vec![0],
        ),
        (
            bound_function::point(owner, bound_function::HEADER, Some(0)),
            vec![0; 8],
        ),
    ] {
        assert_eq!(
            decode_point(&key, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }

    let mut key = closure_key(owner);
    key.key.push(0);
    assert_eq!(
        decode_point(&key, &[]).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    key.space = Space::Heap;
    assert!(decode_point(&key, &[]).unwrap().is_none());
}

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod guest {
    use super::*;
    use crate::{
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{
            finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
            memory::MemoryGroup,
            MemoryStore, Store,
        },
        vm::{
            compartment_global, create_finalization_cells_compartment, run_delivery,
            DeliveryProgress,
        },
    };

    const COMPARTMENT: u64 = 1;

    fn execute(group: &mut MemoryGroup<'_>, source: &str) -> [u8; 32] {
        create_finalization_cells_compartment(group, COMPARTMENT, &[]).unwrap();
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
        let progress = run_delivery(group, COMPARTMENT, source, 200_000).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::Quiescent { .. }),
            "{progress:?}"
        );
        artifact.identity()
    }

    fn global_object(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> ObjectId {
        let key: Vec<_> = name.encode_utf16().collect();
        let Value::Object(id) = Heap::new(group).get_property(global, &key).unwrap() else {
            panic!("expected object at {name}");
        };
        id
    }

    fn inventory(group: &MemoryGroup<'_>) -> Vec<Role> {
        let source = group.finalization_inventory().unwrap();
        let allowance = Budget {
            record_operations: 64,
            logical_bytes: 1 << 20,
        };
        let mut cursor = None;
        let mut roles = Vec::new();
        loop {
            match source
                .next_point(cursor.as_ref(), allowance)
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
                InventoryResult::Deferred => panic!("guest inventory budget exhausted"),
            }
        }
    }

    #[test]
    fn guest_records_preserve_capture_owners_and_typed_successors() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        let artifact = execute(
            &mut group,
            r#"
                globalThis.held = {};
                function outer() {
                    const captured = held;
                    return function named() { return captured; };
                }
                globalThis.closure = outer();
                globalThis.home = { method() { return super.label; } };
                globalThis.method = home.method;
                globalThis.bound = method.bind(home, held);
                globalThis.ctor = function () {
                    globalThis.arrow = () => [this, new.target];
                };
                globalThis.receiver = new ctor();
            "#,
        );
        let global = compartment_global(&mut group, COMPARTMENT)
            .unwrap()
            .unwrap();
        let closure = global_object(&mut group, global, "closure");
        let held = global_object(&mut group, global, "held");
        let home = global_object(&mut group, global, "home");
        let method = global_object(&mut group, global, "method");
        let bound = global_object(&mut group, global, "bound");
        let arrow = global_object(&mut group, global, "arrow");
        let ctor = global_object(&mut group, global, "ctor");
        let receiver = global_object(&mut group, global, "receiver");
        let roles = inventory(&group);

        let scopes = roles
            .iter()
            .find_map(|role| match role {
                Role::Closure {
                    owner,
                    artifact: code,
                    function,
                    compartment,
                    global: home_global,
                    scopes,
                } if *owner == closure => {
                    assert_eq!(
                        (*code, *compartment, *home_global),
                        (artifact, COMPARTMENT, global)
                    );
                    assert_ne!(*function, 0);
                    Some(scopes)
                }
                _ => None,
            })
            .unwrap();
        let capture = roles
            .iter()
            .find_map(|role| match role {
                Role::ScopedBinding {
                    scope,
                    name,
                    mutable: false,
                    initialized: true,
                    value: Some(Identity::Object(id)),
                } if name == "captured" && *id == held => Some(*scope),
                _ => None,
            })
            .unwrap();
        assert!(scopes.contains(&capture));
        assert!(roles.contains(&Role::ScopedBinding {
            scope: *scopes.last().unwrap(),
            name: "named".into(),
            mutable: false,
            initialized: true,
            value: Some(Identity::Object(closure)),
        }));
        assert!(roles.contains(&Role::MethodHome {
            owner: method,
            home
        }));
        assert!(roles.contains(&Role::BoundTarget {
            owner: bound,
            target: Identity::Object(method)
        }));
        assert!(roles.contains(&Role::BoundReceiver {
            owner: bound,
            value: Some(Identity::Object(home))
        }));
        assert!(roles.contains(&Role::BoundHeader {
            owner: bound,
            arguments: BoundArguments { count: 1, bytes: 9 }
        }));
        assert!(roles.contains(&Role::BoundArgument {
            owner: bound,
            index: 0,
            width: 9,
            value: Some(Identity::Object(held))
        }));
        assert!(roles.contains(&Role::ArrowReceiver {
            owner: arrow,
            value: Some(Identity::Object(receiver))
        }));
        assert!(roles.contains(&Role::ArrowNewTarget {
            owner: arrow,
            target: Some(Identity::Object(ctor))
        }));
    }

    #[test]
    fn guest_derived_arrow_points_to_its_live_receiver_binding() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        execute(
            &mut group,
            r#"
                class Parent {}
                class Child extends Parent {
                    constructor() {
                        super();
                        globalThis.arrow = () => this;
                    }
                }
                globalThis.ctor = Child;
                globalThis.receiver = new Child();
            "#,
        );
        let global = compartment_global(&mut group, COMPARTMENT)
            .unwrap()
            .unwrap();
        let arrow = global_object(&mut group, global, "arrow");
        let ctor = global_object(&mut group, global, "ctor");
        let receiver = global_object(&mut group, global, "receiver");
        let roles = inventory(&group);
        let scope = roles
            .iter()
            .find_map(|role| match role {
                Role::DerivedArrow { owner, scope } if *owner == arrow => Some(*scope),
                _ => None,
            })
            .unwrap();
        assert!(roles.contains(&Role::DerivedReceiver {
            scope,
            constructor: ctor,
            target: Identity::Object(ctor),
            receiver: Some(Identity::Object(receiver)),
        }));
    }
}
