use super::*;
use crate::{
    heap::{compartment, object_key, promise},
    program_wire::{code_key, compile_artifact_for_profile, load_for_profile, CompiledArtifact},
    store::StoreErrorKind,
    vm::global_identity_key,
};

use super::super::PROFILE;

type Record = (PointKey, Vec<u8>);

fn id(number: u64) -> ObjectId {
    ObjectId::from_bytes(number.to_be_bytes())
}

fn host(home: u64, global: ObjectId) -> [Record; 3] {
    [
        (
            compartment::compartment_key(home),
            global.to_bytes().to_vec(),
        ),
        (global_identity_key(global), vec![1]),
        (object_key(global, 1), vec![1]),
    ]
}

fn guest(home: u64, global: ObjectId, receiver: ObjectId) -> [Record; 4] {
    [
        (
            PointKey {
                space: Space::Allocation,
                key: b"script-compartment".to_vec(),
            },
            home.to_be_bytes().to_vec(),
        ),
        (compartment::guest_key(home), receiver.to_bytes().to_vec()),
        (
            object_key(receiver, compartment::RECEIVER),
            [&[1][..], &home.to_be_bytes(), &global.to_bytes()].concat(),
        ),
        (object_key(receiver, 1), vec![1]),
    ]
}

fn code(artifact: &CompiledArtifact) -> Record {
    (code_key(&artifact.identity()), artifact.bytes().to_vec())
}

fn source(artifact: &CompiledArtifact) -> [u8; 32] {
    load_for_profile(artifact.bytes(), PROFILE)
        .unwrap()
        .source_digest()
        .unwrap()
}

fn grant(home: u64, guest: bool, source: [u8; 32], code: [u8; 32]) -> Record {
    let prefix = if guest {
        &b"admit-guest:"[..]
    } else {
        &b"admit:"[..]
    };
    (
        PointKey {
            space: Space::Execution,
            key: [prefix, &home.to_be_bytes(), &source].concat(),
        },
        code.to_vec(),
    )
}

fn image(records: impl IntoIterator<Item = Record>) -> Image {
    let mut image = Image::default();
    for (key, value) in records {
        assert!(image.observe(&key, &value).unwrap());
    }
    image
}

fn check_all(image: &Image) -> Result<Vec<Joined>, StoreError> {
    let mut results = Vec::new();
    let mut after = None;
    while let Some(key) = image.next_key(after) {
        results.push(image.verify(key)?);
        after = Some(key);
    }
    Ok(results)
}

fn assert_corrupt<T: core::fmt::Debug>(result: Result<T, StoreError>, reason: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains(reason), "{}", error.diagnostic);
}

// FINREACH-COVERAGE-1, CLEANUP69-TUPLE-1
#[test]
fn unreferenced_code_must_match_the_registration_profile() {
    use super::super::references::{local_references, local_references_for};

    let active = RegistrationProfile::Active;
    let cleanup = RegistrationProfile::Cleanup;
    for (profile, crossed) in [(active, cleanup), (cleanup, active)] {
        let artifact = compile_artifact_for_profile("() => 1;", profile.script()).unwrap();
        let (key, bytes) = code(&artifact);

        let mut image = Image::for_profile(profile);
        assert!(image.observe(&key, &bytes).unwrap());
        assert_eq!(check_all(&image).unwrap(), vec![Joined::NoEdges]);
        assert_eq!(
            image.artifact(artifact.identity()).unwrap(),
            Artifact {
                source: load_for_profile(&bytes, profile.script())
                    .unwrap()
                    .source_digest()
                    .unwrap(),
                functions: 1,
            }
        );
        assert_eq!(
            local_references_for(profile, &key, &bytes).unwrap(),
            Some(vec![])
        );

        let mut crossed_image = Image::for_profile(crossed);
        assert_corrupt(crossed_image.observe(&key, &bytes), "artifact");
        assert_eq!(crossed_image.next_key(None), None);
        assert_corrupt(local_references_for(crossed, &key, &bytes), "artifact");
        if profile == active {
            assert!(Image::default().observe(&key, &bytes).unwrap());
            assert_eq!(local_references(&key, &bytes).unwrap(), Some(vec![]));
        } else {
            assert_corrupt(Image::default().observe(&key, &bytes), "profile-68");
            assert_corrupt(local_references(&key, &bytes), "profile-68");
        }
    }
}

#[test]
fn verified_code_and_numeric_grants_can_be_unused_but_executables_need_an_exact_home_grant() {
    let artifact = compile_artifact_for_profile("() => 1;", PROFILE).unwrap();
    let other = compile_artifact_for_profile("() => 2;", PROFILE).unwrap();
    let binding = source(&artifact);
    let home = u64::MAX;
    let identity = artifact.identity();
    let row = grant(home, false, binding, identity);
    let image = image([code(&artifact), code(&other), row.clone()]);
    let key = Key::Grant {
        home,
        guest: false,
        source: binding,
    };
    assert_eq!(
        image.verify(key).unwrap(),
        Joined::Grant {
            home,
            guest: false,
            artifact: identity,
        }
    );
    assert_eq!(
        image.verify(Key::Artifact(other.identity())).unwrap(),
        Joined::NoEdges
    );
    assert_corrupt(
        image.require_grant(home, identity),
        "missing compartment global",
    );

    let ready =
        self::image(
            host(home, id(1))
                .into_iter()
                .chain([code(&artifact), code(&other), row]),
        );
    assert_eq!(
        ready.require_grant(home, identity).unwrap(),
        Artifact {
            source: binding,
            functions: 1,
        }
    );
    assert_corrupt(
        ready.require_grant(home, other.identity()),
        "no exact compartment grant",
    );
    assert!(check_all(&ready).is_ok());

    let absent = self::image([grant(home, false, binding, identity)]);
    assert_corrupt(absent.verify(key), "has no Code artifact");
    let wrong = self::image([code(&other), grant(home, false, binding, other.identity())]);
    assert_corrupt(wrong.verify(key), "source disagrees");
    let misplaced = self::image([code(&artifact), grant(home, true, binding, identity)]);
    assert_corrupt(
        misplaced.verify(Key::Grant {
            home,
            guest: true,
            source: binding,
        }),
        "guest grant has no guest compartment",
    );
    assert_corrupt(
        Image::default().observe(&code_key(&identity), other.bytes()),
        "digest disagrees",
    );
}

#[test]
fn guest_indexes_reject_missing_roles_or_wrong_brands_in_both_directions() {
    let home = u64::MAX;
    let global = id(10);
    let receiver = id(11);
    let full: Vec<_> = host(home, global)
        .into_iter()
        .chain(guest(home, global, receiver))
        .collect();
    let complete = image(full.clone());
    assert_eq!(complete.next_key(None), Some(Key::GuestAllocationFrontier));
    assert_eq!(complete.require_compartment(home).unwrap(), global);
    assert_eq!(
        complete.verify(Key::Guest(home)).unwrap(),
        Joined::Guest { home, receiver }
    );
    assert!(check_all(&complete).is_ok());

    for (missing, key, reason) in [
        (0, Key::GlobalMarker(global), "orphaned global identity"),
        (1, Key::Global(home), "missing compartment global identity"),
        (
            2,
            Key::Guest(home),
            "missing or wrong authority object brand",
        ),
        (3, Key::Guest(home), "outside issued frontier"),
        (
            4,
            Key::Receiver(receiver),
            "orphaned or inconsistent guest receiver",
        ),
        (5, Key::Guest(home), "disagrees with receiver brand"),
        (
            6,
            Key::Guest(home),
            "missing or wrong authority object brand",
        ),
    ] {
        let mut incomplete = full.clone();
        incomplete.remove(missing);
        assert_corrupt(image(incomplete).verify(key), reason);
    }
    let mut wrong = full.clone();
    wrong[2].1 = vec![1, 0];
    assert_corrupt(
        Image::default().observe(&wrong[2].0, &wrong[2].1),
        "object metadata",
    );

    let mut wrong = full.clone();
    wrong[5].1[9..].copy_from_slice(&id(12).to_bytes());
    assert_corrupt(
        image(wrong).require_compartment(home),
        "disagrees with receiver brand",
    );

    let mut wrong = full;
    wrong[3].1 = (home - 1).to_be_bytes().to_vec();
    assert_corrupt(
        image(wrong).verify(Key::GuestAllocationFrontier),
        "frontier has no matching registration",
    );
}

#[test]
fn reverse_global_and_endowment_probes_check_exact_ids_and_allow_detached_constructors() {
    let global = id(1);
    let authority = id(2);
    let constructor = id(3);
    let operation = u32::MAX;
    let constructor_marker = (object_key(constructor, compartment::CONSTRUCTOR), vec![1]);
    let enrolled = (
        promise::endowment_home_key(authority, operation),
        10u64.to_be_bytes().to_vec(),
    );
    // A constructor record carries no home. A dormant code grant is similarly
    // valid even if it cannot yet be used for a persisted executable.
    let mut image = image(host(10, global).into_iter().chain([
        constructor_marker.clone(),
        (object_key(constructor, 1), Object::Function.encode()),
        enrolled.clone(),
        (object_key(authority, 1), Object::Function.encode()),
    ]));
    assert_eq!(
        image.verify(Key::Constructor(constructor)).unwrap(),
        Joined::NoEdges
    );
    assert_eq!(image.require_endowment(authority, operation).unwrap(), 10);
    assert_corrupt(
        image.require_endowment(authority, 0),
        "missing exact endowment operation",
    );
    assert_corrupt(
        image.observe(&compartment::compartment_key(11), &global.to_bytes()),
        "duplicate global registration or identity",
    );
    assert_eq!(image.require_compartment(10).unwrap(), global);

    assert_corrupt(
        self::image([constructor_marker]).verify(Key::Constructor(constructor)),
        "missing or wrong authority object brand",
    );
    assert_corrupt(
        self::image([
            enrolled,
            (object_key(authority, 1), Object::Function.encode()),
        ])
        .require_endowment(authority, operation),
        "missing compartment global",
    );
}

#[test]
fn guest_allocation_does_not_reactivate_an_older_numeric_grant() {
    use crate::{
        program_wire::install_for_profile,
        store::{
            finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
            MemoryStore, Store,
        },
        vm::{
            admit_guest_compartment, create_finalization_cells_compartment, run_delivery,
            DeliveryProgress,
        },
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile("() => 3;", PROFILE).unwrap();
    let home = u64::MAX;
    install_for_profile(&mut group, home, &artifact, PROFILE).unwrap();
    let create = "globalThis.child = new Compartment();";
    let setup = compile_artifact_for_profile(create, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &setup, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, create, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let identity = artifact.identity();
    let binding = source(&artifact);
    for admitted in [false, true] {
        if admitted {
            admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
        }
        let source = group.finalization_inventory().unwrap();
        let mut after = None;
        let mut image = Image::default();
        loop {
            let budget = Budget {
                record_operations: 32,
                logical_bytes: 262_144,
            };
            match source.next_point(after.as_ref(), budget).outcome.unwrap() {
                InventoryResult::Point { cursor, value } => {
                    image.observe(cursor.key(), &value).unwrap();
                    after = Some(cursor);
                }
                InventoryResult::Exhausted => break,
                InventoryResult::Deferred => panic!("budget should advance"),
            }
        }
        let facts = check_all(&image).unwrap();
        assert!(facts.contains(&Joined::Grant {
            home,
            guest: false,
            artifact: identity
        }));
        assert_eq!(
            facts.contains(&Joined::Grant {
                home,
                guest: true,
                artifact: identity
            }),
            admitted,
        );
        if admitted {
            assert_eq!(image.require_grant(home, identity).unwrap().source, binding);
        } else {
            assert_corrupt(
                image.require_grant(home, identity),
                "no exact compartment grant",
            );
        }
    }
}

#[test]
fn object_endpoints_require_issued_public_headers() {
    let allocation = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    let mut image = image([
        (allocation, 3u64.to_be_bytes().to_vec()),
        (object_key(id(1), 1), Object::Ordinary.encode()),
        (object_key(id(2), 1), Object::WeakMap.encode()),
        (object_key(id(4), 1), Object::Ordinary.encode()),
    ]);
    for tag in [async_from_sync::OBJECT_TAG, async_generators::HANDLER_TAG] {
        assert!(!image.observe(&object_key(id(3), 1), &[tag]).unwrap());
        assert_corrupt(
            image.observe(&object_key(id(3), 1), &[tag, 0]),
            "private handler",
        );
    }
    image.require_object(id(1)).unwrap();
    image.require_object(id(2)).unwrap();
    assert_corrupt(image.require_object(id(3)), "object header");
    assert_corrupt(image.require_object(id(4)), "allocation frontier");
}

#[test]
fn weak_objects_and_registry_callbacks_require_their_exact_runtime_roles() {
    use pigiron_proxy_record::{encode, ProxyRecord, MAX_RECORD_BYTES};
    use pigiron_proxy_slots::{ProxyKind, ProxyLinks, ProxySlots, RevokerSlot};

    let record = |role| {
        let mut bytes = [0; MAX_RECORD_BYTES];
        let width = encode(&role, &mut bytes).unwrap();
        bytes[..width].to_vec()
    };
    let revoked = |kind| {
        record(ProxyRecord::Proxy(ProxySlots {
            kind,
            links: ProxyLinks::Revoked,
        }))
    };
    let realm = 10;
    let global = id(1);
    let scope = id(2);
    let callback = id(3);
    let revoked_callable = id(4);
    let revoked_noncallable = id(5);
    let inactive_revoker = id(6);
    let endowment = id(7);
    let image = image(host(realm, global).into_iter().chain([
        (
            PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            endowment.to_bytes().to_vec(),
        ),
        (object_key(scope, 1), Object::DerivedScope.encode()),
        (object_key(callback, 1), Object::MethodFunction.encode()),
        (
            object_key(revoked_callable, 1),
            revoked(ProxyKind::Callable),
        ),
        (
            object_key(revoked_noncallable, 1),
            revoked(ProxyKind::NonCallable),
        ),
        (
            object_key(inactive_revoker, 1),
            record(ProxyRecord::Revoker(RevokerSlot::Inactive)),
        ),
        (object_key(endowment, 1), Object::Function.encode()),
        (
            promise::endowment_home_key(endowment, 11),
            realm.to_be_bytes().to_vec(),
        ),
    ]));

    image.require_guest_object(revoked_noncallable).unwrap();
    image.require_guest_object(inactive_revoker).unwrap();
    image.require_object(scope).unwrap();
    assert_corrupt(image.require_guest_object(scope), "derived scope");

    for callback in [
        LocalNode::Object(callback),
        LocalNode::Object(revoked_callable),
        LocalNode::Object(inactive_revoker),
        LocalNode::Intrinsic("Map"),
        LocalNode::ByteOut {
            authority: endowment,
            operation: 11,
        },
    ] {
        image.require_registry_callback(realm, callback).unwrap();
    }
    for callback in [
        LocalNode::Object(global),
        LocalNode::Object(revoked_noncallable),
        LocalNode::Object(scope),
        LocalNode::WellKnownSymbol("iterator"),
    ] {
        assert_corrupt(
            image.require_registry_callback(realm, callback),
            "not callable",
        );
    }
    assert_corrupt(
        image.require_registry_callback(
            realm,
            LocalNode::ByteOut {
                authority: endowment,
                operation: 12,
            },
        ),
        "missing exact endowment",
    );
    assert_corrupt(
        image.require_registry_callback(realm + 1, LocalNode::Object(callback)),
        "missing compartment global",
    );
}

// FINREACH-COVERAGE-1. A declaration still belongs to a compartment when
// there is no object edge that could force a later endpoint check.
#[test]
fn every_declaration_requires_a_home_even_without_an_object_value() {
    use crate::{
        heap::{encode_value, Value},
        vm::lexical_key,
    };
    let home = 7_u64;
    let declaration = PointKey {
        space: Space::Execution,
        key: [
            b"script-function-name/".as_slice(),
            &home.to_be_bytes(),
            b"f",
        ]
        .concat(),
    };
    let primitive = [vec![3], encode_value(&Value::Undefined)].concat();
    let bindings = [
        (lexical_key(home, "x"), vec![1]),
        (lexical_key(home, "y"), primitive),
        (declaration, vec![1]),
    ];
    for binding in &bindings {
        assert_corrupt(
            check_all(&image([binding.clone()])),
            "missing compartment global",
        );
    }
    let joined = image(host(home, id(1)).into_iter().chain(bindings));
    let checks = check_all(&joined).unwrap();
    assert_eq!(checks.len(), 3); // global, identity marker and shared home
}

#[test]
fn root_and_lexical_aliases_share_one_guest_role_check() {
    use crate::{
        heap::{encode_value, root_key, Value},
        vm::lexical_key,
    };
    let object = id(2);
    let value = encode_value(&Value::Object(object));
    let mut projection = image([
        (root_key("saved"), value.clone()),
        (lexical_key(0, "alias"), [vec![2], value].concat()),
    ]);
    assert_corrupt(
        projection.verify(Key::GuestRootObject(object)),
        "missing guest object header",
    );
    for (key, body) in host(0, id(1)).into_iter().chain([
        (object_key(object, 1), vec![1]),
        (
            PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            object.to_bytes().to_vec(),
        ),
    ]) {
        projection.observe(&key, &body).unwrap();
    }
    assert_eq!(check_all(&projection).unwrap().len(), 4);
}
