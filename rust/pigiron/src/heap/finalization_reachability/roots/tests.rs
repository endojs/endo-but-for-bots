use crate::{
    compiler::ScriptProfile,
    heap::{Heap, Native, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, CompiledArtifact},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind, StoreGroup,
    },
    vm::{
        admit_guest_compartment, compartment_global, create_finalization_cells_compartment,
        run_delivery, DeliveryProgress, Endowment,
    },
};

use super::*;

const BASE: u64 = 0;
const CHILD: u64 = u64::MAX;

fn run(group: &mut impl StoreGroup, source: &str) -> CompiledArtifact {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, BASE, &artifact, PROFILE).unwrap();
    let outcome = run_delivery(group, BASE, source, 100_000).unwrap();
    assert!(
        matches!(outcome, DeliveryProgress::Quiescent { .. }),
        "{outcome:?}"
    );
    artifact
}

fn property(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> Value {
    let key: Vec<_> = name.encode_utf16().collect();
    Heap::new(group).get_property(global, &key).unwrap()
}

fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = property(group, global, name) else {
        panic!("missing guest object {name}");
    };
    id
}

// FINREACH-COVERAGE-1, FINREACH-IDENTITY-1
#[test]
fn profile_68_guest_points_pair_code_grants_with_their_compartments_and_artifacts() {
    const CHILD_SCRIPT: &str = "let childLexical = Symbol();";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(
        &mut group,
        BASE,
        &[Endowment {
            name: "emit".into(),
            tag: 37,
        }],
    )
    .unwrap();
    let setup = run(
        &mut group,
        r#"
            var receiver = new Compartment();
            var declaredVar = {};
            function declaredFunction() { return declaredVar; }
            const kept = declaredVar;
            let mutable = 42;
            const \u{10400}a\u200c2 = kept;
            var $é2;
        "#,
    );
    let child_artifact = compile_artifact_for_profile(CHILD_SCRIPT, PROFILE).unwrap();
    admit_guest_compartment(&mut group, BASE, "receiver", &child_artifact).unwrap();
    let dispatch = run(
        &mut group,
        "receiver.evaluate('let childLexical = Symbol();');",
    );
    let base_global = compartment_global(&mut group, BASE).unwrap().unwrap();
    let child_global = compartment_global(&mut group, CHILD).unwrap().unwrap();
    let receiver = object(&mut group, base_global, "receiver");
    let constructor = object(&mut group, base_global, "Compartment");
    let child_constructor = object(&mut group, child_global, "Compartment");
    let kept = object(&mut group, base_global, "declaredVar");
    let Value::Native(Native::ByteOut { identity, tag }) =
        property(&mut group, base_global, "emit")
    else {
        panic!("expected an output capability");
    };
    assert_eq!(tag, 37);
    let mut heap = Heap::for_initialization(&mut group);
    heap.set_root("stored value", &Value::Object(kept)).unwrap();
    heap.set_root("", &Value::Undefined).unwrap();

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
            InventoryResult::Deferred => panic!("guest fixture must fit the inventory allowance"),
        }
    }

    let expected = [
        Role::NamedRoot {
            name: "stored value".into(),
            value: Some(Identity::Object(kept)),
        },
        Role::NamedRoot {
            name: String::new(),
            value: None,
        },
        Role::GlobalRegistration {
            compartment: BASE,
            global: base_global,
        },
        Role::GlobalRegistration {
            compartment: CHILD,
            global: child_global,
        },
        Role::GlobalIdentityMarker {
            global: base_global,
        },
        Role::GlobalIdentityMarker {
            global: child_global,
        },
        Role::GuestRegistration {
            compartment: CHILD,
            receiver,
        },
        Role::GuestAllocationFrontier { last: CHILD },
        Role::Receiver {
            receiver,
            compartment: CHILD,
            global: child_global,
        },
        Role::ConstructorMarker { constructor },
        Role::ConstructorMarker {
            constructor: child_constructor,
        },
        Role::LexicalBinding {
            compartment: BASE,
            name: "kept".into(),
            mutable: false,
            initialized: true,
            value: Some(Identity::Object(kept)),
        },
        Role::LexicalBinding {
            compartment: BASE,
            name: "mutable".into(),
            mutable: true,
            initialized: true,
            value: None,
        },
        Role::LexicalBinding {
            compartment: BASE,
            name: "𐐀a\u{200c}2".into(),
            mutable: false,
            initialized: true,
            value: Some(Identity::Object(kept)),
        },
        Role::LexicalBinding {
            compartment: CHILD,
            name: "childLexical".into(),
            mutable: true,
            initialized: true,
            value: Some(Identity::DynamicSymbol(
                crate::heap::DynamicSymbolId::read(&1u64.to_be_bytes()).unwrap(),
            )),
        },
        Role::DeclaredGlobalName {
            compartment: BASE,
            name: "receiver".into(),
        },
        Role::DeclaredGlobalName {
            compartment: BASE,
            name: "declaredVar".into(),
        },
        Role::DeclaredGlobalName {
            compartment: BASE,
            name: "declaredFunction".into(),
        },
        Role::DeclaredGlobalName {
            compartment: BASE,
            name: "$é2".into(),
        },
        Role::EndowmentHome {
            authority: identity,
            operation: 37,
            compartment: BASE,
        },
    ];
    for role in &expected {
        assert_eq!(
            roles.iter().filter(|observed| observed == &role).count(),
            1,
            "{role:?}"
        );
    }

    for (artifact, compartment, guest) in [
        (&setup, BASE, false),
        (&dispatch, BASE, false),
        (&child_artifact, CHILD, true),
    ] {
        let identity = artifact.identity();
        let matching: Vec<_> = roles
            .iter()
            .filter_map(|role| match role {
                Role::CodeArtifact {
                    identity: found,
                    source,
                    functions,
                } if *found == identity => Some((*source, *functions)),
                _ => None,
            })
            .collect();
        let [(source, functions)] = matching.as_slice() else {
            panic!("expected exactly one verified Code artifact for {identity:?}");
        };
        assert_eq!(*functions, usize::from(identity == setup.identity()));
        assert!(roles.contains(&Role::CodeGrant {
            compartment,
            guest,
            source: *source,
            artifact: identity
        }));
    }
    assert_eq!(roles.len(), expected.len() + 6, "{roles:?}");
}

fn point(space: Space, key: &[u8]) -> PointKey {
    PointKey {
        space,
        key: key.to_vec(),
    }
}

// FINREACH-COVERAGE-1
#[test]
fn malformed_known_points_fail_and_unowned_families_remain_unclassified() {
    let zero = 0u64.to_be_bytes();
    let one = 1u64.to_be_bytes();
    let artifact = compile_artifact_for_profile("0;", PROFILE).unwrap();
    let crossed = compile_artifact_for_profile("0;", ScriptProfile::WeakCollections67).unwrap();
    let mut aliased_receiver = vec![1];
    aliased_receiver.extend(one);
    aliased_receiver.extend(one);
    let cases = [
        (point(Space::Root, b"heap:\xff"), vec![0]),
        (point(Space::Root, b"heap:foo"), vec![0, 0]),
        (point(Space::Root, b"script-global/"), one.to_vec()),
        (
            point(Space::Root, &[b"script-global/".as_slice(), &zero].concat()),
            zero.to_vec(),
        ),
        (
            point(Space::Root, &[b"script-guest/".as_slice(), &zero].concat()),
            one.to_vec(),
        ),
        (
            point(
                Space::Root,
                &[b"script-global-identity/".as_slice(), &one].concat(),
            ),
            vec![1, 0],
        ),
        (
            point(Space::Heap, &[&[14][..], &one].concat()),
            aliased_receiver,
        ),
        (
            point(Space::Heap, &[&[15][..], &one, &[0]].concat()),
            vec![1],
        ),
        (
            point(Space::Allocation, b"script-compartment"),
            zero.to_vec(),
        ),
        (
            point(
                Space::Execution,
                &[b"script-lexical/".as_slice(), &zero, b"x"].concat(),
            ),
            vec![0, 4],
        ),
        (
            point(
                Space::Execution,
                &[b"script-function-name/".as_slice(), &zero].concat(),
            ),
            vec![1],
        ),
        (
            point(
                Space::Execution,
                &[b"script-endowment-home/".as_slice(), &one].concat(),
            ),
            zero.to_vec(),
        ),
        (
            point(
                Space::Execution,
                &[b"admit-guest:".as_slice(), &zero, &[1; 32]].concat(),
            ),
            vec![7; 32],
        ),
        (point(Space::Code, &[0; 32]), artifact.bytes().to_vec()),
        (
            point(Space::Code, &crossed.identity()),
            crossed.bytes().to_vec(),
        ),
    ];
    for (key, value) in cases {
        assert_eq!(
            decode_point(&key, &value).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    for (prefix, record) in [
        (b"script-lexical/".as_slice(), [0]),
        (b"script-function-name/".as_slice(), [1]),
    ] {
        for bad_name in [
            b"two words".as_slice(),
            b"some/path",
            b"1first",
            b"raw\\u0061",
            b"\xff",
        ] {
            let key = point(Space::Execution, &[prefix, &zero, bad_name].concat());
            assert_eq!(
                decode_point(&key, &record).unwrap_err().kind,
                StoreErrorKind::Corrupt,
                "{key:?}",
            );
        }
    }
    for key in [
        point(Space::Execution, b"script-scope/"),
        point(Space::Execution, b"script-closure/"),
        point(Space::Execution, b"script-global/"),
        point(Space::Allocation, b"finalization-cell"),
    ] {
        assert_eq!(decode_point(&key, &[]).unwrap(), None, "{key:?}");
    }
}
