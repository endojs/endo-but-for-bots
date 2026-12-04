use super::*;
use crate::{
    heap::{bound_function, encode_value, object_key, Heap, Value},
    program_wire::{code_key, compile_artifact_for_profile, load_for_profile},
    store::StoreErrorKind,
    vm::{arrow_this_key, closure_key, global_identity_key},
};

type Record = (PointKey, Vec<u8>);

fn id(number: u64) -> ObjectId {
    ObjectId::from_bytes(number.to_be_bytes())
}

fn header(owner: u64, object: Object) -> Record {
    (object_key(id(owner), 1), object.encode())
}

fn scope_key(owner: u64, name: &str) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-scope/".as_slice(),
            &owner.to_be_bytes(),
            name.as_bytes(),
        ]
        .concat(),
    }
}

fn capture(owner: u64, artifact: [u8; 32], global: u64, function: u32, scopes: &[u64]) -> Record {
    let mut record = artifact.to_vec();
    record.extend(function.to_be_bytes());
    record.extend(1u64.to_be_bytes());
    record.extend(global.to_be_bytes());
    for scope in scopes {
        record.extend(scope.to_be_bytes());
    }
    (closure_key(id(owner)), record)
}

fn grant(artifact: [u8; 32], source: [u8; 32]) -> Record {
    (
        PointKey {
            space: Space::Execution,
            key: [b"admit:".as_slice(), &1u64.to_be_bytes(), &source].concat(),
        },
        artifact.to_vec(),
    )
}

fn images(records: impl IntoIterator<Item = Record>) -> (Image, authority::Image) {
    let mut image = Image::default();
    let mut authority = authority::Image::default();
    for (key, record) in records {
        image.observe(&key, &record).unwrap();
        authority.observe(&key, &record).unwrap();
    }
    (image, authority)
}

fn assert_corrupt<T: core::fmt::Debug>(result: Result<T, StoreError>, message: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains(message), "{}", error.diagnostic);
}

#[test]
fn closure_requires_exact_grant_and_site_with_independent_scope_and_binding_checks() {
    let artifact = compile_artifact_for_profile("() => 1;", PROFILE).unwrap();
    let program = load_for_profile(artifact.bytes(), PROFILE).unwrap();
    let digest = artifact.identity();
    let mut records = vec![
        header(1, Object::Ordinary),
        header(2, Object::Ordinary),
        header(3, Object::Function),
        // A native plain Function can be present without any Script closure.
        header(4, Object::Function),
        capture(3, digest, 1, 1, &[2]),
        (compartment::compartment_key(1), id(1).to_bytes().to_vec()),
        (global_identity_key(id(1)), vec![1]),
        (code_key(&digest), artifact.bytes().to_vec()),
        grant(digest, program.source_digest().unwrap()),
        (arrow_this_key(id(3)), vec![0]),
        (
            scope_key(2, "saved"),
            [&[2][..], &encode_value(&Value::Object(id(1)))].concat(),
        ),
    ];
    let key = Key::Callable(id(3));
    let (image, authority) = images(records.clone());
    let joined = image.verify(&key, &authority).unwrap();
    let site = joined.site.unwrap();
    assert_eq!(site.artifact, digest);
    assert_eq!(site.function, 1);
    assert_eq!(
        image.verify_site(site, &program).unwrap(),
        SiteObligations {
            class_role: None,
            private_captures: false,
            synthetic_home: false,
            derived_constructor: None,
        }
    );
    assert_eq!(
        image
            .verify(&Key::Scope(id(3), 0), &authority)
            .unwrap()
            .edges()
            .collect::<Vec<_>>(),
        [(LocalNode::Object(id(3)), LocalNode::Object(id(2)))],
    );
    assert_eq!(
        image
            .verify(&Key::Binding(id(2), "saved".into()), &authority)
            .unwrap()
            .edges()
            .collect::<Vec<_>>(),
        [(LocalNode::Object(id(2)), LocalNode::Object(id(1)))],
    );
    let mut after = None;
    while let Some(point) = image.next_key(after.as_ref()) {
        assert_ne!(point, Key::Callable(id(4)));
        after = Some(point);
    }
    let different = compile_artifact_for_profile("() => 2;", PROFILE).unwrap();
    assert_corrupt(
        image.verify_site(site, &load_for_profile(different.bytes(), PROFILE).unwrap()),
        "wrong verified Code",
    );

    for (replacement, expected) in [
        (capture(3, digest, 99, 1, &[2]), "global disagrees"),
        (capture(3, digest, 1, 2, &[2]), "coordinate outside"),
        (
            grant([9; 32], program.source_digest().unwrap()),
            "no exact compartment grant",
        ),
        (header(3, Object::Ordinary), "invalid owner brand"),
    ] {
        let mut broken = records.clone();
        broken.retain(|(key, _)| *key != replacement.0);
        broken.push(replacement);
        let (image, authority) = images(broken);
        assert_corrupt(image.verify(&key, &authority), expected);
    }

    records.retain(|(key, _)| *key != arrow_this_key(id(3)));
    let (image, authority) = images(records.clone());
    let site = image.verify(&key, &authority).unwrap().site.unwrap();
    assert_corrupt(
        image.verify_site(site, &program),
        "lexical captures disagree",
    );
    records[1] = header(2, Object::Function);
    let (image, authority) = images(records);
    assert_corrupt(
        image.verify(&Key::Scope(id(3), 0), &authority),
        "lexical scope",
    );
    assert_corrupt(
        image.verify(&Key::Binding(id(2), "saved".into()), &authority),
        "lexical scope",
    );
}

fn bound(owner: u64, slot: u8, suffix: &[u8]) -> PointKey {
    let mut key = bound_function::header_key(id(owner));
    *key.key.last_mut().unwrap() = slot;
    key.key.extend_from_slice(suffix);
    key
}

#[test]
fn bound_extent_checks_reverse_ownership_bytes_and_constructor_kind() {
    let records = vec![
        header(
            2,
            Object::BoundFunction {
                constructible: false,
            },
        ),
        (object_key(id(2), property::PROTOTYPE_PREFIX), vec![1]),
        (
            bound(2, bound_function::HEADER, &[]),
            [1u32.to_be_bytes(), 1u32.to_be_bytes()].concat(),
        ),
        (
            bound(2, bound_function::TARGET, &[]),
            encode_value(&Value::Native(Native::PromiseThen)),
        ),
        (bound(2, bound_function::RECEIVER, &[]), vec![0]),
        (bound(2, bound_function::ARGUMENT, &[0; 4]), vec![0]),
    ];
    let point = Key::Callable(id(2));
    let (image, authority) = images(records.clone());
    assert_eq!(image.verify(&point, &authority).unwrap().edges().count(), 1);
    assert_eq!(
        image
            .verify(&Key::BoundArgument(id(2), 0), &authority)
            .unwrap()
            .edges()
            .count(),
        0
    );
    for (index, message) in [
        (1, "prototype override"),
        (2, "missing bound function"),
        (3, "missing bound function"),
        (4, "missing bound function"),
        (5, "argument extent"),
    ] {
        let mut broken = records.clone();
        broken.remove(index);
        let (image, authority) = images(broken);
        assert_corrupt(image.verify(&point, &authority), message);
    }
    let mut wrong = records.clone();
    wrong[0] = header(
        2,
        Object::BoundFunction {
            constructible: true,
        },
    );
    let (image, authority) = images(wrong);
    assert_corrupt(
        image.verify(&point, &authority),
        "constructor brand disagrees",
    );
    let mut hole = records;
    hole[5].0 = bound(2, bound_function::ARGUMENT, &1u32.to_be_bytes());
    let (image, authority) = images(hole);
    assert_corrupt(image.verify(&point, &authority), "argument extent");
    assert_corrupt(
        image.verify(&Key::BoundArgument(id(2), 1), &authority),
        "outside owner extent",
    );
}

#[test]
fn wrong_and_absent_native_closure_and_derived_pairs_are_rejected() {
    for (kind, point, message) in [
        (
            Object::MethodFunction,
            Key::Callable(id(1)),
            "missing callable companion",
        ),
        (
            Object::ConstructibleClosure,
            Key::Callable(id(1)),
            "missing callable companion",
        ),
        (
            Object::DerivedScope,
            Key::DerivedScope(id(1)),
            "missing derived receiver",
        ),
    ] {
        let (image, authority) = images([header(1, kind)]);
        assert_eq!(image.next_key(None), Some(point.clone()));
        assert_corrupt(image.verify(&point, &authority), message);
    }
    let mut image = Image::default();
    for tag in [
        crate::heap::async_from_sync::OBJECT_TAG,
        crate::heap::async_generators::HANDLER_TAG,
    ] {
        assert!(!image.observe(&object_key(id(1), 1), &[tag]).unwrap());
    }
}

#[test]
fn guest_closures_join_method_home_bound_capture_and_named_self_scope() {
    use crate::{
        program_wire::install_for_profile,
        store::{
            finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
            MemoryStore, Store, StoreGroup,
        },
        vm::{
            compartment_global, create_finalization_cells_compartment, run_delivery,
            DeliveryProgress,
        },
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        const base = { method() { return {}; } };
        globalThis.object = {
            __proto__: base,
            method() {
                const captured = {};
                return () => [captured, super.method()];
            }
        };
        globalThis.arrow = object.method();
        globalThis.named = function self() { return self; };
        globalThis.saved = {};
        globalThis.bound = named.bind(object, saved);
        class Parent {}
        class Child extends Parent {
            constructor() {
                super();
                globalThis.derivedArrow = () => this;
                globalThis.targetArrow = () => new.target;
            }
            static makeArrow() { return () => super.name; }
        }
        globalThis.child = new Child();
        globalThis.staticArrow = Child.makeArrow();
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    fn object(group: &mut impl StoreGroup, owner: ObjectId, name: &str) -> ObjectId {
        let Value::Object(id) = Heap::new(group)
            .get_property(owner, &name.encode_utf16().collect::<Vec<_>>())
            .unwrap()
        else {
            panic!("expected object for {name}");
        };
        id
    }
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let arrow = object(&mut group, global, "arrow");
    let bound = object(&mut group, global, "bound");
    let home = object(&mut group, global, "object");
    let named = object(&mut group, global, "named");
    let saved = object(&mut group, global, "saved");
    let child = object(&mut group, global, "child");
    let derived_arrow = object(&mut group, global, "derivedArrow");
    let target_arrow = object(&mut group, global, "targetArrow");
    let static_arrow = object(&mut group, global, "staticArrow");
    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut after = None;
    let mut records = Vec::new();
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                records.push((cursor.key().clone(), value));
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("expected inventory advance"),
        }
    }
    let program = load_for_profile(artifact.bytes(), PROFILE).unwrap();
    let (image, authority) = images(records.clone());
    let mut after = None;
    let mut edges = Vec::new();
    let mut sites = BTreeMap::new();
    while let Some(key) = image.next_key(after.as_ref()) {
        let joined = image.verify(&key, &authority).unwrap_or_else(|error| {
            if let Key::Scope(owner, index) = &key {
                let scope = image.scopes[&(*owner, *index)];
                panic!(
                    "{key:?}, scope {scope:?}, is derived {}: {error}",
                    matches!(image.headers.get(&scope), Some(Object::DerivedScope))
                );
            }
            panic!("{key:?}: {error}")
        });
        if let Some(site) = joined.site {
            sites.insert(site.owner, image.verify_site(site, &program).unwrap());
        }
        edges.extend(joined.edges());
        after = Some(key);
    }
    let scope = edges
        .iter()
        .find_map(|(from, to)| match (*from, *to) {
            (LocalNode::Object(owner), LocalNode::Object(scope))
                if owner == derived_arrow
                    && matches!(image.headers.get(&scope), Some(Object::DerivedScope)) =>
            {
                Some(scope)
            }
            _ => None,
        })
        .expect("derived arrow retains its exact receiver scope");
    assert!(edges.contains(&(LocalNode::Object(scope), LocalNode::Object(child))));
    assert_eq!(
        sites[&derived_arrow].derived_constructor,
        Some(image.derived[&scope].constructor),
    );
    assert_eq!(sites[&static_arrow].derived_constructor, None);
    for owner in [target_arrow, static_arrow] {
        assert!(edges.iter().any(|(from, to)| {
            *from == LocalNode::Object(owner)
                && matches!(to, LocalNode::Object(target) if sites.get(target).is_some_and(|site|
                    site.class_role == Some(ClassRole::ExplicitDerivedConstructor)))
        }));
    }
    for edge in [
        (LocalNode::Object(arrow), LocalNode::Object(home)),
        (LocalNode::Object(bound), LocalNode::Object(saved)),
        (LocalNode::Object(bound), LocalNode::Object(named)),
    ] {
        assert!(edges.contains(&edge), "{edge:?}");
    }

    records.retain(|(key, _)| {
        !(key.space == Space::Execution
            && key.key.starts_with(b"script-scope/")
            && key.key.ends_with(b"self"))
    });
    let (image, authority) = images(records);
    let site = image
        .verify(&Key::Callable(named), &authority)
        .unwrap()
        .site
        .unwrap();
    assert_corrupt(
        image.verify_site(site, &program),
        "immutable closure self binding",
    );
}

#[test]
fn effective_derived_target_counts_the_terminal_constructor_in_dispatch_depth() {
    let limit = u64::from(crate::vm::MAX_CALL_DEPTH);
    let mut rows = vec![header(1, Object::ConstructibleClosure)];
    for owner in 2..=limit + 1 {
        rows.push(header(
            owner,
            Object::BoundFunction {
                constructible: true,
            },
        ));
        rows.push((
            bound(owner, bound_function::TARGET, &[]),
            encode_value(&Value::Object(id(owner - 1))),
        ));
    }
    let (image, authority) = images(rows.clone());
    let operand = |n| Identity::Object(id(n));
    assert!(image.is_derived_target(operand(limit), &authority).unwrap());
    assert!(!image
        .is_derived_target(operand(limit + 1), &authority)
        .unwrap());
    // The extra wrapper is a valid function in its own right.
    assert!(image
        .is_constructor(operand(limit + 1), &authority)
        .unwrap());
    rows[0] = header(1, Object::Function);
    let (image, authority) = images(rows);
    assert!(!image.is_derived_target(operand(3), &authority).unwrap());
}
