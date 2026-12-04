use super::*;
use crate::{
    heap::{
        classes::{
            class_builder_key, class_builder_owner_key, class_constructor_key,
            class_element_arrow_key, class_field_key, class_member_key, ClassLifecycle,
        },
        derived::{derived_heritage_key, derived_heritage_owner_key},
        encode_value,
        private_classes::{private_class_method_key, private_class_scope_key, private_element_key},
        Native,
    },
    store::StoreErrorKind,
};

fn id(number: u64) -> ObjectId {
    ObjectId::from_bytes(number.to_be_bytes())
}

#[test]
fn builder_and_heritage_keep_all_three_activation_namespaces_and_reverse_slots() {
    for (kind, suspension) in [
        (0, SuspensionId::Async(ContinuationId(u64::MAX))),
        (1, SuspensionId::Generator(id(u64::MAX))),
        (2, SuspensionId::AsyncGenerator(ContinuationId(u64::MAX))),
    ] {
        let raw = ClassBuilderOwner {
            kind,
            id: u64::MAX,
            slot: 255,
        };
        let owner = FrameSlot {
            suspension,
            slot: 255,
        };
        let builder = ClassBuilder {
            constructor: id(3),
            opener: u32::MAX,
            next_member: 1,
        };
        let heritage = SavedHeritage {
            scope: id(2),
            opener: 12,
        };
        for (point, record, role) in [
            (
                class_builder_key(raw.kind, raw.id, raw.slot),
                builder.encode(),
                Role::Builder { owner, builder },
            ),
            (
                class_builder_owner_key(builder.constructor),
                raw.encode(),
                Role::BuilderOwner {
                    constructor: builder.constructor,
                    owner,
                },
            ),
            (
                derived_heritage_key(raw),
                heritage.encode(),
                Role::Heritage {
                    owner,
                    scope: heritage.scope,
                    opener: heritage.opener,
                },
            ),
            (
                derived_heritage_owner_key(heritage.scope),
                raw.encode(),
                Role::HeritageOwner {
                    scope: heritage.scope,
                    owner,
                },
            ),
        ] {
            assert_eq!(decode_point(&point, &record).unwrap(), Some(role));
        }
    }
}

#[test]
fn private_native_receiver_and_field_identity_use_exact_canonical_roles() {
    let scope = id(2);
    let receiver = Value::Native(Native::ByteOut {
        identity: id(1),
        tag: u32::MAX,
    });
    let key = private_element_key(&receiver, scope, u32::MAX, PROFILE).unwrap();
    let receiver = Identity::ByteOut {
        authority: id(1),
        operation: u32::MAX,
    };
    let symbol = PROFILE.manifest().symbol("iterator").unwrap();
    for (record, element) in [
        (
            PrivateElement::Field(Value::Symbol(symbol)).encode(),
            PrivateSlot::Field(Some(Identity::WellKnownSymbol(symbol))),
        ),
        (
            PrivateElement::Field(Value::Null).encode(),
            PrivateSlot::Field(None),
        ),
        (PrivateElement::Accessor.encode(), PrivateSlot::Accessor),
        (PrivateElement::Method.encode(), PrivateSlot::Method),
    ] {
        assert_eq!(
            decode_point(&key, &record).unwrap(),
            Some(Role::PrivateElement {
                receiver,
                scope,
                ordinal: u32::MAX,
                element
            }),
        );
    }
    let native = Value::Native(Native::Map);
    let key = private_element_key(&native, scope, 0, PROFILE).unwrap();
    assert_eq!(
        decode_point(&key, &[1]).unwrap(),
        Some(Role::PrivateElement {
            receiver: Identity::Intrinsic(PROFILE.manifest().intrinsic("Map").unwrap()),
            scope,
            ordinal: 0,
            element: PrivateSlot::Method,
        }),
    );
    let key = class_field_key(id(3), 0);
    let text = vec![0xd800, 0, 0xdc00];
    assert_eq!(
        decode_point(&key, &encode_value(&Value::String(text.clone()))).unwrap(),
        Some(Role::FieldKey {
            constructor: id(3),
            offset: 0,
            key: FieldKey::String(text)
        }),
    );
}

#[test]
fn malformed_locally_known_class_records_fail_and_unrelated_namespaces_are_declined() {
    let constructor = id(3);
    let class = ClassConstructor {
        function: 0,
        opener: 0,
        prototype: id(2),
        scope: id(1),
        lifecycle: ClassLifecycle::Building,
    };
    let mut wrong_brand = class;
    wrong_brand.prototype = id(3);
    let method = ClassMember {
        constructor,
        offset: 0,
    };
    let scope = PrivateClassScope {
        constructor,
        abandonment: PrivateClassScope::ACTIVE,
    };
    let builder = ClassBuilder {
        constructor,
        opener: 0,
        next_member: 0,
    };
    let key = private_element_key(&Value::Object(id(4)), id(1), 0, PROFILE).unwrap();
    let mut broken_key = key.clone();
    broken_key.key[PRIVATE_ELEMENT_PREFIX.len() + 1] = 0;
    let heritage = SavedHeritage {
        scope: id(1),
        opener: 0,
    };
    let raw = ClassBuilderOwner {
        kind: 0,
        id: 1,
        slot: 0,
    };
    for (key, record) in [
        (
            class_constructor_key(constructor),
            class.encode()[..24].to_vec(),
        ),
        (class_constructor_key(constructor), wrong_brand.encode()),
        (class_member_key(constructor), method.encode()),
        (class_builder_key(3, 1, 0), builder.encode()),
        (class_builder_key(1, 0, 0), builder.encode()),
        (class_builder_key(2, 1, 256), builder.encode()),
        (
            class_builder_owner_key(constructor),
            raw.encode()[..12].to_vec(),
        ),
        (derived_heritage_key(raw), heritage.encode()[..11].to_vec()),
        (derived_heritage_owner_key(heritage.scope), vec![0; 13]),
        (
            class_field_key(constructor, 0),
            encode_value(&Value::Object(id(1))),
        ),
        (
            class_element_arrow_key(constructor),
            constructor.to_bytes().to_vec(),
        ),
        (private_class_scope_key(constructor), scope.encode()),
        (
            private_class_method_key(id(4), 0),
            id(4).to_bytes().to_vec(),
        ),
        (key, vec![1, 0]),
        (broken_key, vec![0, 0]),
    ] {
        assert_eq!(
            decode_point(&key, &record).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}",
        );
    }
    let mut wrong_space = class_constructor_key(constructor);
    wrong_space.space = Space::Root;
    assert_eq!(decode_point(&wrong_space, &class.encode()).unwrap(), None);
    assert_eq!(
        decode_point(
            &crate::heap::derived::derived_arrow_key(id(2)),
            &id(1).to_bytes()
        )
        .unwrap(),
        None,
    );
}

#[test]
fn guest_class_roles_include_private_values_synthetic_arrows_and_suspended_owners() {
    use crate::{
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile},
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
        globalThis.sym = Symbol('field');
        globalThis.payload = {};
        class Parent { get datum() { return 17; } }
        class C extends Parent {
            [sym] = () => [super.datum, this.#field];
            #field = payload;
            #method() { return this.#field; }
            get #accessor() { return this.#method(); }
            set #accessor(v) { this.#field = v; }
            reveal() { return this.#accessor; }
            static #value = payload;
        }
        globalThis.ctor = C;
        globalThis.receiver = new C();
        globalThis.arrow = receiver[sym];
        try {
            class Lost {
                #earlier() {}
                [(globalThis.escaped = o => #earlier in o, 'saved')]() {}
                [(() => { throw 9; })()]() {}
                #later() {}
            }
        } catch (error) { if (error !== 9) throw error; }
        const gate = new Promise(() => {});
        (async function () { class Parked { [await gate]() {} } })();
        (async function () { class Waiting extends (await gate, C) {} })();
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let outcome = run_delivery(&mut group, 1, source, 100_000).unwrap();
    assert!(
        matches!(outcome, DeliveryProgress::Quiescent { .. }),
        "{outcome:?}"
    );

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
    let constructor = object(&mut group, global, "ctor");
    let receiver = object(&mut group, global, "receiver");
    let payload = object(&mut group, global, "payload");
    let arrow = object(&mut group, global, "arrow");
    let Value::DynamicSymbol(symbol) = Heap::new(&mut group)
        .get_property(global, &"sym".encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("expected computed field Symbol");
    };

    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut after = None;
    let mut roles = Vec::new();
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                roles.extend(decode_point(cursor.key(), &value).unwrap());
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("expected inventory advance"),
        }
    }
    let scope = roles
        .iter()
        .find_map(|role| match role {
            Role::Constructor { owner, class } if *owner == constructor => {
                assert_eq!(class.lifecycle, ClassLifecycle::Complete);
                Some(class.scope)
            }
            _ => None,
        })
        .unwrap();
    assert!(roles.contains(&Role::PrivateScope {
        scope,
        authority: PrivateClassScope {
            constructor,
            abandonment: PrivateClassScope::ACTIVE
        },
    }));
    assert!(roles.contains(&Role::ElementArrow {
        owner: arrow,
        constructor
    }));
    assert!(roles.iter().any(|role| matches!(
        role, Role::FieldKey { constructor: owner, key: FieldKey::Symbol(Identity::DynamicSymbol(name)), .. }
        if *owner == constructor && *name == symbol
    )));
    for owner in [constructor, receiver] {
        assert!(roles.iter().any(|role| matches!(
            role,
            Role::PrivateElement { receiver: Identity::Object(owner_id), scope: owner_scope, element: PrivateSlot::Field(Some(Identity::Object(value))), .. }
            if *owner_id == owner && *owner_scope == scope && *value == payload
        )));
    }
    for element in [PrivateSlot::Method, PrivateSlot::Accessor] {
        assert!(roles.iter().any(|role| matches!(
            role, Role::PrivateElement { receiver: Identity::Object(owner), scope: owner_scope, element: installed, .. }
                if *owner == receiver && *owner_scope == scope && *installed == element
        )));
    }
    let methods: Vec<_> = roles
        .iter()
        .filter_map(|role| match role {
            Role::PrivateMethod {
                scope: owner,
                offset,
                callable,
            } if *owner == scope => Some((*offset, *callable)),
            _ => None,
        })
        .collect();
    assert_eq!(methods.len(), 3);
    for (offset, owner) in methods {
        assert!(roles.contains(&Role::Member {
            owner,
            member: ClassMember {
                constructor,
                offset
            }
        }));
    }

    let builder = roles
        .iter()
        .find_map(|role| match role {
            Role::Builder { owner, builder } => Some((*owner, *builder)),
            _ => None,
        })
        .expect("formed class is suspended");
    assert!(matches!(builder.0.suspension, SuspensionId::Async(_)));
    assert!(roles.contains(&Role::BuilderOwner {
        constructor: builder.1.constructor,
        owner: builder.0
    }));
    assert!(roles.iter().any(|role| matches!(role,
        Role::Constructor { owner, class } if *owner == builder.1.constructor && class.lifecycle == ClassLifecycle::Building
    )));
    let heritage = roles
        .iter()
        .find_map(|role| match role {
            Role::Heritage { owner, scope, .. } => Some((*owner, *scope)),
            _ => None,
        })
        .expect("preformation class is suspended");
    assert!(matches!(heritage.0.suspension, SuspensionId::Async(_)));
    assert_ne!(builder.0, heritage.0);
    assert!(roles.contains(&Role::HeritageOwner {
        scope: heritage.1,
        owner: heritage.0
    }));
    let (abandoned_scope, abandoned) = roles
        .iter()
        .find_map(|role| match role {
            Role::PrivateScope { scope, authority }
                if authority.abandonment != PrivateClassScope::ACTIVE =>
            {
                Some((*scope, *authority))
            }
            _ => None,
        })
        .expect("escaped lexical environment preserves abandoned scope");
    assert!(roles.iter().any(|role| matches!(
        role, Role::Constructor { owner, class }
            if *owner == abandoned.constructor && class.lifecycle == ClassLifecycle::Abandoned
    )));
    assert_eq!(
        roles
            .iter()
            .filter(|role| matches!(
                role, Role::PrivateMethod { scope, .. } if *scope == abandoned_scope
            ))
            .count(),
        1,
    );
}
