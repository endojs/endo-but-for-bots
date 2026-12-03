use super::*;
use crate::{
    heap::inventory::{AsyncFrameSlotKind, AsyncFrameValueEncoding, PointEdge},
    heap::{encode_value, object_key, property_key, root_key},
    store::StoreErrorKind,
};
use pigiron_promise_jobs::ContinuationId;

fn object(number: u64) -> ObjectId {
    ObjectId::read(&number.to_be_bytes()).unwrap()
}

fn classify(key: &PointKey, record: &[u8]) -> Result<ProjectionFact, StoreError> {
    match classify_projection_point(OBJECT_METHODS_FORMAT, key, record, usize::MAX)? {
        ProjectionClassification::Fact(fact) => Ok(fact),
        ProjectionClassification::Insufficient { .. } => unreachable!(),
    }
}

#[test]
fn grant_accounts_for_all_supplied_bytes_before_validation() {
    let key = root_key("sample");
    let malformed = [4, 3];
    let required = 1 + key.key.len() + malformed.len();
    assert_eq!(
        classify_projection_point(OBJECT_METHODS_FORMAT, &key, &malformed, required - 1).unwrap(),
        ProjectionClassification::Insufficient { required },
    );
    assert_eq!(
        classify_projection_point(OBJECT_METHODS_FORMAT, &key, &malformed, required)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt,
    );
    assert_eq!(
        classify_projection_point("16+consumer-invoke-1", &key, &malformed, required)
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat,
    );

    let artifact = PointKey {
        space: Space::Code,
        key: vec![0; 32],
    };
    let opaque = vec![0xff; 200_000];
    assert_eq!(
        classify_projection_point(OBJECT_METHODS_FORMAT, &artifact, &opaque, 1024).unwrap(),
        ProjectionClassification::Insufficient {
            required: 1 + artifact.key.len() + opaque.len(),
        },
    );
    assert_eq!(
        classify(&artifact, &opaque).unwrap(),
        ProjectionFact::CoverageBlocker
    );
}

#[test]
fn roots_headers_and_prototypes_keep_local_identities() {
    let owner = object(34);
    let other = object(12);
    assert_eq!(
        classify(&root_key("r\0é"), &encode_value(&Value::Object(owner))).unwrap(),
        ProjectionFact::NamedRoot {
            name: "r\0é".to_owned(),
            edges: vec![ProjectionEdge::Object(owner)],
        },
    );
    assert_eq!(
        classify(&object_key(owner, OBJECT_PREFIX), &[1]).unwrap(),
        ProjectionFact::OrdinaryObject { owner },
    );
    assert_eq!(
        projection_named_root_name(&root_key("r\0é")).unwrap(),
        "r\0é"
    );
    let prototype = object_key(owner, PROTOTYPE_PREFIX);
    assert_eq!(
        classify(&prototype, &encode_value(&Value::Object(other))).unwrap(),
        ProjectionFact::Prototype {
            owner,
            edges: vec![ProjectionEdge::Object(other)],
        },
    );
    assert_eq!(
        classify(&prototype, &encode_value(&Value::Null)).unwrap(),
        ProjectionFact::Prototype {
            owner,
            edges: vec![]
        },
    );
    assert_eq!(
        classify(&prototype, &encode_value(&Value::Object(owner)))
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt,
    );
}

#[test]
fn descriptor_keys_edges_and_accessor_slots_are_exact() {
    let owner = object(1);
    let callable = object(2);
    let name = vec![0, 0xd800, 0xffff];
    let address = property_key(owner, &name);
    assert_eq!(
        projection_property_key(&address).unwrap(),
        ProjectionPropertyKey::String(name.clone()),
    );
    let value = Value::Native(Native::ByteOut {
        identity: callable,
        tag: 7,
    });
    assert_eq!(
        classify(
            &address,
            &OwnProperty::encode_data(&value, false, true, false)
        )
        .unwrap(),
        ProjectionFact::Property {
            owner,
            key: ProjectionPropertyKey::String(name.clone()),
            kind: ProjectionDescriptorKind::Data,
            edges: vec![ProjectionEdge::Endowment {
                identity: callable,
                tag: 7
            }],
        },
    );
    for (getter, setter) in [(false, true), (true, false), (false, false), (true, true)] {
        let record = OwnProperty::encode_accessor(
            getter.then_some(Value::Object(callable)),
            setter.then_some(Value::Object(callable)),
            false,
            true,
        );
        assert_eq!(
            classify(&address, &record).unwrap(),
            ProjectionFact::Property {
                owner,
                key: ProjectionPropertyKey::String(name.clone()),
                kind: ProjectionDescriptorKind::Accessor { getter, setter },
                edges: vec![
                    ProjectionEdge::Object(callable);
                    usize::from(getter) + usize::from(setter)
                ],
            },
        );
    }

    for (symbol_name, prefix, suffix) in [
        ("species", SPECIES_PROPERTY_PREFIX, &b""[..]),
        ("iterator", SYMBOL_PREFIX, &b"iterator"[..]),
    ] {
        let symbol = PROFILE.manifest().symbol(symbol_name).unwrap();
        let mut address = object_key(owner, prefix);
        address.key.extend_from_slice(suffix);
        assert_eq!(
            projection_property_key(&address).unwrap(),
            ProjectionPropertyKey::Symbol(symbol),
        );
        let record = OwnProperty::encode_accessor(
            Some(Value::Object(callable)),
            Some(Value::Object(callable)),
            false,
            true,
        );
        assert_eq!(
            classify(&address, &record).unwrap(),
            ProjectionFact::Property {
                owner,
                key: ProjectionPropertyKey::Symbol(symbol),
                kind: ProjectionDescriptorKind::Accessor {
                    getter: true,
                    setter: true
                },
                edges: vec![
                    ProjectionEdge::Object(callable),
                    ProjectionEdge::Object(callable),
                    ProjectionEdge::WellKnownSymbol(symbol),
                ],
            },
        );
    }
}

#[test]
fn recognized_malformed_records_fail_closed() {
    let owner = object(1);
    let mut root = root_key("");
    root.key.push(0xff);
    let mut property = property_key(owner, &[]);
    property.key.push(0);
    let mut species = object_key(owner, SYMBOL_PREFIX);
    species.key.extend_from_slice(b"species");
    let cases = [
        (root, &[0][..]),
        (object_key(owner, OBJECT_PREFIX), &[1, 0]),
        (object_key(owner, OBJECT_PREFIX), &[2]),
        (object_key(owner, PROTOTYPE_PREFIX), &[3]),
        (property, &[0]),
        (species, &[0]),
        (property_key(owner, &[]), &[8, 0, 5]),
        (property_key(owner, &[]), &[10, 7, 0]),
    ];
    for (key, record) in cases {
        assert_eq!(
            classify(&key, record).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
    assert_eq!(
        classify(&object_key(owner, OBJECT_PREFIX), &[4]).unwrap(),
        ProjectionFact::CoverageBlocker,
    );
}

#[test]
fn local_async_value_facts_preserve_scalar_payload_and_typed_reference() {
    let owner = ContinuationId(u64::MAX);
    let index = 1u32;
    let key = PointKey {
        space: Space::Execution,
        key: [
            &b"script-async-value/"[..],
            &owner.0.to_be_bytes(),
            &index.to_be_bytes(),
        ]
        .concat(),
    };
    let object = object(27);
    for (value, edge) in [
        (Value::Bool(false), None),
        (Value::Object(object), Some(PointEdge::Object(object))),
    ] {
        let record = [&[1][..], &encode_value(&value)].concat();
        assert_eq!(
            classify(&key, &record).unwrap(),
            ProjectionFact::AsyncFrameSlot {
                candidate: AsyncFrameSlotCandidate {
                    owner,
                    index,
                    kind: AsyncFrameSlotKind::Value(AsyncFrameValueEncoding::PresentOptional),
                    edge,
                },
                record,
            }
        );
    }

    let malformed = [1];
    let required = 1 + key.key.len() + malformed.len();
    assert_eq!(
        classify_projection_point(OBJECT_METHODS_FORMAT, &key, &malformed, required - 1).unwrap(),
        ProjectionClassification::Insufficient { required },
    );
    assert_eq!(
        classify(&key, &malformed).unwrap_err().kind,
        StoreErrorKind::Corrupt,
    );
}

#[test]
fn current_profiles_decode_native_references_and_guest_symbol_descriptors() {
    let owner = object(1);
    let symbol = DynamicSymbolId::new(2).unwrap();
    let native = ScriptProfile::StringFromCodePoint55
        .manifest()
        .intrinsic("String.fromCodePoint")
        .unwrap();
    let key = PointKey {
        space: Space::Heap,
        key: [
            object_key(owner, DYNAMIC_SYMBOL_PREFIX).key,
            symbol.to_bytes().to_vec(),
        ]
        .concat(),
    };
    let well_known = ScriptProfile::StringFromCodePoint55
        .manifest()
        .symbol("iterator")
        .unwrap();
    let cases = [
        (
            root_key("current"),
            encode_value(&Value::DynamicSymbol(symbol)),
            ProjectionFact::NamedRoot {
                name: "current".into(),
                edges: vec![ProjectionEdge::DynamicSymbol(symbol)],
            },
        ),
        (
            object_key(owner, OBJECT_PREFIX),
            Object::Ordinary.encode(),
            ProjectionFact::OrdinaryObject { owner },
        ),
        (
            object_key(owner, PROTOTYPE_PREFIX),
            crate::heap::value::encode_intrinsic_reference(native),
            ProjectionFact::Prototype {
                owner,
                edges: vec![ProjectionEdge::Intrinsic(Native::from_manifest_id(native))],
            },
        ),
        (
            key.clone(),
            OwnProperty::encode_data(&Value::DynamicSymbol(symbol), false, true, false),
            ProjectionFact::Property {
                owner,
                key: ProjectionPropertyKey::DynamicSymbol(symbol),
                kind: ProjectionDescriptorKind::Data,
                edges: vec![
                    ProjectionEdge::DynamicSymbol(symbol),
                    ProjectionEdge::DynamicSymbol(symbol),
                ],
            },
        ),
        (
            PointKey {
                space: Space::Heap,
                key: [object_key(owner, SYMBOL_PREFIX).key, b"iterator".to_vec()].concat(),
            },
            encode_value(&Value::Object(owner)),
            ProjectionFact::Property {
                owner,
                key: ProjectionPropertyKey::Symbol(well_known),
                kind: ProjectionDescriptorKind::Data,
                edges: vec![
                    ProjectionEdge::Object(owner),
                    ProjectionEdge::WellKnownSymbol(well_known),
                ],
            },
        ),
    ];
    for format in [
        STRING_FROM_CODE_POINT_FORMAT,
        STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ] {
        for (key, record, expected) in &cases {
            assert_eq!(
                classify_projection_point(format, key, record, usize::MAX).unwrap(),
                ProjectionClassification::Fact(expected.clone()),
            );
        }
        let mut bad_key = key.clone();
        bad_key.key[9..].fill(0);
        assert_eq!(
            classify_projection_point(format, &bad_key, &[0], usize::MAX)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
    }
    assert_eq!(
        classify(&key, &[0]).unwrap(),
        ProjectionFact::CoverageBlocker
    );
    assert_eq!(
        classify(&cases[2].0, &cases[2].1).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn current_profiles_respect_the_heap_bounds_for_objects_and_wide_values() {
    let owner = object(1);
    let header = object_key(owner, OBJECT_PREFIX);
    let set = Object::Set(Default::default()).encode();
    assert_eq!(set.len(), targets::MAX_TARGET_HEADER_BYTES);
    assert_eq!(
        classify(&header, &set).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );

    let mut payload = vec![1; crate::compiler::bigint_literal::MAX_BIGINT_PAYLOAD];
    payload[0] = 0;
    let values = [
        Value::BigInt(crate::heap::BigInt::from_payload(&payload).unwrap()),
        Value::String(vec![0xd800; crate::heap::MAX_STRING_UNITS]),
    ];
    let property = property_key(owner, &[0xdfff]);
    let root = root_key("wide");
    for format in [
        STRING_FROM_CODE_POINT_FORMAT,
        STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ] {
        assert_eq!(
            classify_projection_point(format, &header, &set, usize::MAX).unwrap(),
            ProjectionClassification::Fact(ProjectionFact::CoverageBlocker),
        );
        assert_eq!(
            classify_projection_point(
                format,
                &header,
                &[1; targets::MAX_TARGET_HEADER_BYTES + 1],
                usize::MAX,
            )
            .unwrap_err()
            .kind,
            StoreErrorKind::Corrupt,
        );
        for value in &values {
            let record = encode_value(value);
            assert_eq!(record.len(), MAX_VALUE_BYTES);
            let required = 1 + root.key.len() + record.len();
            assert_eq!(
                classify_projection_point(format, &root, &record, required - 1).unwrap(),
                ProjectionClassification::Insufficient { required },
            );
            assert_eq!(
                classify_projection_point(format, &root, &record, required).unwrap(),
                ProjectionClassification::Fact(ProjectionFact::NamedRoot {
                    name: "wide".into(),
                    edges: vec![],
                }),
            );
            let mut descriptor = OwnProperty::encode_data(value, false, true, false);
            assert_eq!(descriptor.len(), 2 + MAX_VALUE_BYTES);
            assert_eq!(
                classify_projection_point(format, &property, &descriptor, usize::MAX).unwrap(),
                ProjectionClassification::Fact(ProjectionFact::Property {
                    owner,
                    key: ProjectionPropertyKey::String(vec![0xdfff]),
                    kind: ProjectionDescriptorKind::Data,
                    edges: vec![],
                }),
            );
            descriptor.push(0);
            assert_eq!(
                classify_projection_point(format, &property, &descriptor, usize::MAX)
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt,
            );
        }
    }
}

#[test]
fn successor_projection_resolves_intrinsics_with_the_selected_manifest() {
    for name in ["Array.prototype.toString", "TypedArray.prototype.join"] {
        let record = [&[7, 17][..], name.as_bytes()].concat();
        let key = root_key("method");
        assert_eq!(
            classify_projection_point(STRING_FROM_CODE_POINT_FORMAT, &key, &record, usize::MAX)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
        let native = Native::from_manifest_id(
            ScriptProfile::ArrayPrototypeToString56
                .manifest()
                .intrinsic(name)
                .unwrap(),
        );
        for format in [
            ARRAY_PROTOTYPE_TO_STRING_FORMAT,
            ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        ] {
            assert_eq!(
                classify_projection_point(format, &key, &record, usize::MAX).unwrap(),
                ProjectionClassification::Fact(ProjectionFact::NamedRoot {
                    name: "method".into(),
                    edges: vec![ProjectionEdge::Intrinsic(native)],
                }),
            );
        }
    }
}
