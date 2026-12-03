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
