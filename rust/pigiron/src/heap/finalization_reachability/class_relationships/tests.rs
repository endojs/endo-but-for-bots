use super::*;
use crate::{
    heap::{classes::class_constructor_key, object_key, Heap},
    program_wire::{compile_artifact_for_profile, install_for_profile, load_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreGroup,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

use super::super::closure_relationships;

type Record = (PointKey, Vec<u8>);

const SOURCE: &str = r#"
    globalThis.sym = Symbol('field');
    globalThis.payload = {};
    class C {
        [sym] = () => [super.toString(), this.#first];
        #first = payload;
        #second = payload;
        #method() { return this.#second; }
        get #accessor() { return this.#method(); }
        expose() { return this.#accessor; }
        static #staticMethod() { return 1; }
    }
    globalThis.ctor = C;
    globalThis.receiver = new C();
    globalThis.arrow = receiver[sym];
    globalThis.reader = o => o.expose();
"#;

struct Fixture {
    records: Vec<Record>,
    program: ScriptProgram,
    constructor: ObjectId,
    receiver: ObjectId,
    payload: ObjectId,
    arrow: ObjectId,
}

fn object(group: &mut impl StoreGroup, owner: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = Heap::new(group)
        .get_property(owner, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("expected object for {name}");
    };
    id
}

fn fixture() -> Fixture {
    fixture_for(SOURCE)
}

fn fixture_for(source: &str) -> Fixture {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let outcome = run_delivery(&mut group, 1, source, 100_000).unwrap();
    assert!(
        matches!(outcome, DeliveryProgress::Quiescent { .. }),
        "{outcome:?}"
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let constructor = object(&mut group, global, "ctor");
    let receiver = object(&mut group, global, "receiver");
    let payload = object(&mut group, global, "payload");
    let arrow = object(&mut group, global, "arrow");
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
    Fixture {
        records,
        program: load_for_profile(artifact.bytes(), PROFILE).unwrap(),
        constructor,
        receiver,
        payload,
        arrow,
    }
}

fn verify(
    records: &[Record],
    program: &ScriptProgram,
) -> Result<Vec<(LocalNode, LocalNode)>, StoreError> {
    verify_with_parked(records, program, None)
}

fn verify_with_parked(
    records: &[Record],
    program: &ScriptProgram,
    parked: Option<(ClassBuilder, u32)>,
) -> Result<Vec<(LocalNode, LocalNode)>, StoreError> {
    let mut classes = Image::default();
    let mut authority = authority::Image::default();
    let mut closures = closure_relationships::Image::default();
    for (key, record) in records {
        if !matches!(
            classes::decode_point(key, record)?,
            Some(
                Role::Builder { .. }
                    | Role::BuilderOwner { .. }
                    | Role::Heritage { .. }
                    | Role::HeritageOwner { .. }
            )
        ) {
            classes.observe(key, record)?;
        }
        authority.observe(key, record)?;
        closures.observe(key, record)?;
    }
    if let Some((builder, offset)) = parked {
        classes.accept_parked(builder, offset)?;
    }
    let mut edges = Vec::new();
    let mut after = None;
    while let Some(key) = classes.next_key(after) {
        assert_eq!(Some(classes.required_code(key)?), program.identity());
        let joined = classes.verify(key, &authority, program)?;
        let mut plan = joined.plan;
        while let Some(cursor) = plan {
            plan = classes.verify_plan_step(cursor, program)?;
        }
        edges.extend(joined.edges());
        after = Some(key);
    }
    let mut after = None;
    while let Some(key) = closures.next_key(after.as_ref()) {
        let joined = closures.verify(&key, &authority)?;
        if let Some(site) = joined.site {
            let pending = closures.verify_site(site, program)?;
            classes.verify_closure_obligations(site, pending, program)?;
        }
        after = Some(key);
    }
    Ok(edges)
}

#[test]
fn complete_guest_class_proves_plans_private_captures_and_receiver_edges() {
    let test = fixture();
    let edges = verify(&test.records, &test.program).unwrap();
    let scope = test
        .records
        .iter()
        .find_map(
            |(key, record)| match classes::decode_point(key, record).unwrap() {
                Some(Role::Constructor { owner, class }) if owner == test.constructor => {
                    Some(class.scope)
                }
                _ => None,
            },
        )
        .unwrap();
    assert!(edges.contains(&(Obj(test.receiver), Obj(test.payload))));
    assert!(edges.contains(&(Obj(test.receiver), Obj(scope))));
    assert!(edges.contains(&(Obj(test.arrow), Obj(test.constructor))));
    assert!(!edges.contains(&(Obj(scope), Obj(test.receiver))));
    assert!(edges
        .iter()
        .any(|(from, to)| *from == Obj(test.constructor)
            && matches!(to, LocalNode::DynamicSymbol(_))));
}

fn assert_corrupt(result: Result<Vec<(LocalNode, LocalNode)>, StoreError>, reason: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains(reason), "{}", error.diagnostic);
}

#[test]
fn absent_plan_rows_wrong_roles_and_partial_receivers_fail_closed() {
    let test = fixture();
    let find = |predicate: &dyn Fn(Role) -> bool| {
        test.records
            .iter()
            .position(|(key, record)| {
                classes::decode_point(key, record)
                    .unwrap()
                    .is_some_and(predicate)
            })
            .unwrap()
    };
    let private_method = find(&|role| matches!(role, Role::PrivateMethod { .. }));
    let field_key = find(&|role| matches!(role, Role::FieldKey { .. }));
    let instance_marker = find(&|role| {
        matches!(role, Role::PrivateElement {
        receiver: Identity::Object(id), element: PrivateSlot::Method, ..
    } if id == test.receiver)
    });
    let static_marker = find(&|role| {
        matches!(role, Role::PrivateElement {
        receiver: Identity::Object(id), element: PrivateSlot::Method, ..
    } if id == test.constructor)
    });
    let first_field = find(&|role| {
        matches!(role, Role::PrivateElement {
        receiver: Identity::Object(id), element: PrivateSlot::Field(_), ordinal: 0, ..
    } if id == test.receiver)
    });
    for (index, reason) in [
        (private_method, "missing private method"),
        (field_key, "missing instance computed field"),
        (instance_marker, "incomplete private instance method"),
        (static_marker, "missing exact private static marker"),
        (first_field, "not an installation prefix"),
    ] {
        let mut records = test.records.clone();
        records.remove(index);
        assert_corrupt(verify(&records, &test.program), reason);
    }
    let mut records = test.records.clone();
    records[instance_marker].1 = vec![2];
    assert_corrupt(verify(&records, &test.program), "tag disagrees");
}

#[test]
fn building_constructor_observation_defers_the_parked_owner_obligation() {
    let (key, record) = (
        class_constructor_key(ObjectId::from_bytes(3u64.to_be_bytes())),
        ClassConstructor {
            function: 0,
            opener: 0,
            prototype: ObjectId::from_bytes(2u64.to_be_bytes()),
            scope: ObjectId::from_bytes(1u64.to_be_bytes()),
            lifecycle: ClassLifecycle::Building,
        }
        .encode(),
    );
    let mut image = Image::default();
    assert!(image.observe(&key, &record).unwrap());
    assert!(!image
        .observe(
            &object_key(ObjectId::from_bytes(1u64.to_be_bytes()), 1),
            &[crate::heap::async_generators::HANDLER_TAG]
        )
        .unwrap());
}

#[test]
fn complete_default_derived_classes_prove_their_code_plan() {
    let source = SOURCE.replace("class C {", "class C extends Object {");
    let test = fixture_for(&source);
    let edges = verify(&test.records, &test.program).unwrap();
    assert!(edges.contains(&(Obj(test.arrow), Obj(test.constructor))));

    let null_source = source.replace(
        "globalThis.ctor = C;",
        "globalThis.ctor = C; class NullBase extends null {}",
    );
    let test = fixture_for(&null_source);
    verify(&test.records, &test.program).unwrap();
}

const EXPLICIT_DERIVED: &str = r#"
    class Base {}
    class C extends Base {
        constructor(early) {
            const capture = () => [this, new.target];
            if (early) return capture;
            super();
            this.capture = capture;
        }
    }
    globalThis.ctor = C;
    globalThis.receiver = new C(false);
    globalThis.arrow = receiver.capture;
    globalThis.payload = new C(true);
"#;

#[test]
fn complete_explicit_derived_receiver_checks_initialized_and_escaped_uninitialized_scopes() {
    use crate::heap::derived::DerivedBinding;

    let test = fixture_for(EXPLICIT_DERIVED);
    verify(&test.records, &test.program).unwrap();
    let binding_rows: Vec<_> = test
        .records
        .iter()
        .filter_map(|(key, record)| {
            key.key.strip_prefix(DERIVED_BINDING_PREFIX).map(|suffix| {
                (
                    key,
                    ObjectId::read(suffix).unwrap(),
                    DerivedBinding::decode(record, PROFILE).unwrap(),
                )
            })
        })
        .collect();
    assert_eq!(binding_rows.len(), 2);
    assert!(binding_rows
        .iter()
        .any(|(_, _, binding)| binding.receiver == Some(Value::Object(test.receiver))));
    assert!(binding_rows
        .iter()
        .any(|(_, _, binding)| binding.receiver.is_none()));
    let (key, scope, original) = binding_rows
        .into_iter()
        .find(|(_, _, binding)| binding.receiver.is_some())
        .unwrap();
    let base = test
        .records
        .iter()
        .find_map(
            |(key, record)| match classes::decode_point(key, record).unwrap() {
                Some(Role::Constructor { owner, .. }) if owner != test.constructor => Some(owner),
                _ => None,
            },
        )
        .unwrap();

    for (binding, message) in [
        (
            DerivedBinding {
                constructor: base,
                ..original.clone()
            },
            "needs an explicit derived constructor",
        ),
        (
            DerivedBinding {
                receiver: Some(Value::Object(scope)),
                ..original.clone()
            },
            "internal private object",
        ),
        (
            DerivedBinding {
                target: Value::Object(test.receiver),
                ..original
            },
            "receiver binding authority",
        ),
    ] {
        let mut changed = test.records.clone();
        changed
            .iter_mut()
            .find(|(point, _)| point == key)
            .unwrap()
            .1 = binding.encode();
        let error = verify(&changed, &test.program).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.diagnostic.contains(message), "{error}");
    }
}

const LIFECYCLE_ROOTS: &str =
    "globalThis.ctor = globalThis.receiver = globalThis.arrow = globalThis.payload = {};";

#[test]
fn building_uses_parked_prefix_with_static_and_instance_computed_keys() {
    let fixture = fixture_for(&format!(
        r#"{LIFECYCLE_ROOTS}
        async function park() {{
            class C {{
                #early() {{}}
                first() {{}}
                ['field'] = 1;
                static ['staticField'] = 2;
                [(await new Promise(() => {{}}))]() {{}}
                #late() {{}}
            }}
        }}
        park();"#
    ));
    let builder = fixture
        .records
        .iter()
        .find_map(
            |(key, record)| match classes::decode_point(key, record).unwrap() {
                Some(Role::Builder { builder, .. }) => Some(builder),
                _ => None,
            },
        )
        .unwrap();
    let offset = fixture
        .records
        .iter()
        .find_map(|(key, record)| {
            match super::super::async_frames::decode_point(key, record).unwrap() {
                Some(super::super::async_frames::Role::Frame { header, .. }) => {
                    Some(header.await_offset)
                }
                _ => None,
            }
        })
        .unwrap();
    assert_eq!(builder.next_member, 4);
    assert_corrupt(
        verify(&fixture.records, &fixture.program),
        "no verified parked builder",
    );
    verify_with_parked(&fixture.records, &fixture.program, Some((builder, offset))).unwrap();
    let earlier = ClassBuilder {
        next_member: builder.next_member - 1,
        ..builder
    };
    assert_corrupt(
        verify_with_parked(&fixture.records, &fixture.program, Some((earlier, offset))),
        "exceeds verified discovery prefix",
    );
    let later = ClassBuilder {
        next_member: builder.next_member + 1,
        ..builder
    };
    assert_corrupt(
        verify_with_parked(&fixture.records, &fixture.program, Some((later, offset))),
        "advances past its parked suspension",
    );
}

#[test]
fn abandoned_keeps_installed_method_prefix_but_no_computed_field_key() {
    let fixture = fixture_for(&format!(
        r#"{LIFECYCLE_ROOTS}
        try {{
            class C {{
                #first() {{}}
                early() {{}}
                static #second() {{}}
                static picked() {{}}
                ['field'] = 1;
                [(globalThis.arrow = receiver => receiver.#first(), (() => {{ throw 7; }})())]() {{}}
                #late() {{}}
            }}
        }} catch (e) {{}}"#
    ));
    let edges = verify(&fixture.records, &fixture.program).unwrap();
    let (scope_key, scope, private) = fixture
        .records
        .iter()
        .find_map(
            |(key, record)| match classes::decode_point(key, record).unwrap() {
                Some(Role::PrivateScope { scope, authority }) => Some((key, scope, authority)),
                _ => None,
            },
        )
        .unwrap();
    assert_eq!(private.abandonment, 5);
    assert!(edges.contains(&(Obj(scope), Obj(private.constructor))));
    let (_, class) = fixture
        .records
        .iter()
        .find_map(
            |(key, record)| match classes::decode_point(key, record).unwrap() {
                Some(Role::Constructor { owner, class }) if owner == private.constructor => {
                    Some((owner, class))
                }
                _ => None,
            },
        )
        .unwrap();
    let static_method = fixture
        .records
        .iter()
        .find_map(|(key, record)| {
            let Some(Role::Member { owner, member }) = classes::decode_point(key, record).unwrap()
            else {
                return None;
            };
            matches!(
                fixture
                    .program
                    .class_site_at_offset(class.function, member.offset),
                Some((
                    _,
                    Op::ClassMethod {
                        is_static: true,
                        ..
                    }
                ))
            )
            .then_some(owner)
        })
        .unwrap();
    assert!(edges.contains(&(Obj(static_method), Obj(private.constructor))));
    assert!(!fixture.records.iter().any(|(key, record)| {
        matches!(
            classes::decode_point(key, record).unwrap(),
            Some(Role::FieldKey { .. })
        )
    }));
    let mut crossed = fixture.records.clone();
    crossed
        .iter_mut()
        .find(|(key, _)| key == scope_key)
        .unwrap()
        .1 = PrivateClassScope {
        abandonment: 1,
        ..private
    }
    .encode();
    assert_corrupt(
        verify(&crossed, &fixture.program),
        "exceeds verified discovery prefix",
    );

    let mut incomplete = fixture.records.clone();
    incomplete.retain(|(key, record)| {
        !matches!(
            classes::decode_point(key, record).unwrap(),
            Some(Role::PrivateMethod { .. })
        )
    });
    assert_corrupt(
        verify(&incomplete, &fixture.program),
        "missing private method",
    );
}
