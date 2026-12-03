//! Local roles of selected native history points. This decoder performs no I/O.

use crate::{
    compiler::ScriptProfile,
    store::{incompatible_format, PointKey, Space, StoreError, OBJECT_METHODS_FORMAT},
};
use pigiron_intrinsic_manifest::SymbolId;
use pigiron_promise_jobs::{CapabilityId, CompartmentId, PromiseId};

use super::{
    continuation, corrupt, decode_value_for_profile, method_home,
    promise::MAX_VALUE_BYTES,
    property::{OwnProperty, STRING_PROPERTY_PREFIX},
    u64_record, Native, Object, ObjectId, Value, NAMED_ROOT_PREFIX, OBJECT_ALLOCATION_KEY,
};

/// A reference carried by a classified record. Point existence, agreement with
/// other records, and transitive reachability require separate verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PointEdge {
    Object(ObjectId),
    Endowment { identity: ObjectId, tag: u32 },
    Intrinsic(Native),
    WellKnownSymbol(SymbolId),
    AsyncFrame(PointKey),
    Artifact([u8; 32]),
    Compartment(CompartmentId),
    Capability(CapabilityId),
    Promise(PromiseId),
    PendingReaction { promise: PromiseId, index: u64 },
}

/// A record's local role for the diagnostic's current coverage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PointRole {
    NamedRoot(Vec<PointEdge>),
    ActiveAsyncRoot(PointEdge),
    /// Fixed references from the header. Frame-owned slots are unclassified.
    AsyncFrameHeader(Vec<PointEdge>),
    ObjectAllocationFloor(u64),
    OrdinaryObject(ObjectId),
    StringProperty {
        owner: ObjectId,
        edges: Vec<PointEdge>,
    },
    MethodHome {
        callable: ObjectId,
        home: ObjectId,
    },
    /// The point has no local role in this diagnostic, including frame-owned slots.
    Unclassified,
}

/// Inspect one logical point under plain checkpoint format 16. The caller
/// supplies a key and bytes from the same snapshot, for example via
/// `SqliteStore::read`. The diagnostic covers only the roles listed in
/// [`PointRole`]. It does not confer authority to reclaim anything.
pub fn classify_point(
    format: &str,
    key: &PointKey,
    record: &[u8],
) -> Result<PointRole, StoreError> {
    if format != OBJECT_METHODS_FORMAT {
        return Err(incompatible_format());
    }
    let profile = ScriptProfile::ObjectMethods;
    match key.space {
        Space::Root => {
            if let Some(name) = key.key.strip_prefix(NAMED_ROOT_PREFIX) {
                core::str::from_utf8(name).map_err(|_| corrupt("invalid named heap root key"))?;
                if record.len() > MAX_VALUE_BYTES {
                    return Err(corrupt("named heap root exceeds heap bounds"));
                }
                let value = decode_value_for_profile(record, profile)?;
                return Ok(PointRole::NamedRoot(
                    value_edge(value).into_iter().collect(),
                ));
            }
            if let Some(frame) = continuation::inventory_root_frame(&key.key, record)? {
                return Ok(PointRole::ActiveAsyncRoot(PointEdge::AsyncFrame(frame)));
            }
        }
        Space::Allocation if key.key == OBJECT_ALLOCATION_KEY => {
            return Ok(PointRole::ObjectAllocationFloor(u64_record(record)?));
        }
        Space::Heap => match key.key.as_slice() {
            [1, id @ ..] => {
                let id = ObjectId::read(id)?;
                if record.first() == Some(&1) {
                    Object::decode(record, true, profile)?;
                    return Ok(PointRole::OrdinaryObject(id));
                }
            }
            [STRING_PROPERTY_PREFIX, rest @ ..] => {
                let (id, name) = rest
                    .split_at_checked(8)
                    .ok_or_else(|| corrupt("short string property key"))?;
                let owner = ObjectId::read(id)?;
                if name.len() % 2 != 0 || record.len() > 2 + MAX_VALUE_BYTES {
                    return Err(corrupt("invalid string property record length"));
                }
                let edges = match OwnProperty::decode(record, profile)? {
                    OwnProperty::Accessor { get, set, .. } => {
                        get.into_iter().chain(set).filter_map(value_edge).collect()
                    }
                    property => property
                        .into_data()
                        .and_then(value_edge)
                        .into_iter()
                        .collect(),
                };
                return Ok(PointRole::StringProperty { owner, edges });
            }
            _ => {}
        },
        Space::Execution => {
            if let Some(header) = continuation::inventory_frame_header(&key.key, record, profile)? {
                let continuation::ResumeOwner::PendingReaction(index) = header.owner else {
                    return Err(corrupt("committed async frame has a runnable owner"));
                };
                return Ok(PointRole::AsyncFrameHeader(vec![
                    PointEdge::Artifact(header.artifact),
                    PointEdge::Object(header.callee),
                    PointEdge::Compartment(header.home),
                    PointEdge::Object(header.global),
                    PointEdge::Capability(header.result),
                    PointEdge::Promise(header.awaited),
                    PointEdge::PendingReaction {
                        promise: header.awaited,
                        index,
                    },
                ]));
            }
            if let Some(id) = key.key.strip_prefix(method_home::METHOD_HOME_PREFIX) {
                let callable = ObjectId::read(id)?;
                let home = method_home::decode_method_home(record)?;
                if home >= callable {
                    return Err(corrupt("invalid method home identity"));
                }
                return Ok(PointRole::MethodHome { callable, home });
            }
        }
        _ => {}
    }
    Ok(PointRole::Unclassified)
}

fn value_edge(value: Value) -> Option<PointEdge> {
    match value {
        Value::Object(id) => Some(PointEdge::Object(id)),
        Value::Native(Native::ByteOut { identity, tag }) => {
            Some(PointEdge::Endowment { identity, tag })
        }
        Value::Native(native) => Some(PointEdge::Intrinsic(native)),
        Value::Symbol(id) => Some(PointEdge::WellKnownSymbol(id)),
        Value::Undefined
        | Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::BigInt(_) => None,
        Value::DynamicSymbol(_) => unreachable!("dynamic Symbols require format 19"),
    }
}

#[cfg(test)]
mod tests {
    use crate::store::StoreErrorKind;

    use super::{
        super::{encode_value, object_key, property_key, root_key},
        *,
    };

    #[test]
    fn local_roles_keep_typed_references_and_owned_points_distinct() {
        let id = ObjectId::from_bytes(2_u64.to_be_bytes());
        let home = ObjectId::from_bytes(1_u64.to_be_bytes());
        let classify = |key, record: &[u8]| classify_point(OBJECT_METHODS_FORMAT, &key, record);
        let endowment = Native::ByteOut {
            identity: id,
            tag: 3,
        };
        assert_eq!(
            classify(
                root_key("retained"),
                &encode_value(&Value::Native(endowment))
            )
            .unwrap(),
            PointRole::NamedRoot(vec![PointEdge::Endowment {
                identity: id,
                tag: 3
            }]),
        );
        let getter = Value::Object(id);
        let setter = Value::Native(Native::MapSet);
        let descriptor = OwnProperty::encode_accessor(Some(getter), Some(setter), false, true);
        assert_eq!(
            classify(property_key(home, &[]), &descriptor).unwrap(),
            PointRole::StringProperty {
                owner: home,
                edges: vec![PointEdge::Object(id), PointEdge::Intrinsic(Native::MapSet)],
            },
        );
        assert_eq!(
            classify(method_home::method_home_key(id), &home.to_bytes()).unwrap(),
            PointRole::MethodHome { callable: id, home },
        );
        assert_eq!(
            classify(object_key(id, 1), &[method_home::METHOD_FUNCTION_TAG]).unwrap(),
            PointRole::Unclassified,
        );
        let allocation = PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        };
        assert_eq!(
            classify(allocation, &2_u64.to_be_bytes()).unwrap(),
            PointRole::ObjectAllocationFloor(2)
        );
    }

    #[test]
    fn malformed_and_unsupported_points_do_not_acquire_roles() {
        let owner = ObjectId::from_bytes(1_u64.to_be_bytes());
        let mut property = property_key(owner, &[]);
        property.key.push(0);
        let mut async_root = b"script-async/".to_vec();
        async_root.extend(1_u64.to_be_bytes());
        let async_root = PointKey {
            space: Space::Root,
            key: async_root,
        };
        let mut invalid_root = root_key("");
        invalid_root.key.push(0xff);
        for (key, data) in [
            (property, vec![0]),
            (property_key(owner, &[]), vec![8, 0, 2, 0]),
            (object_key(owner, 1), vec![1, 1]),
            (
                method_home::method_home_key(owner),
                owner.to_bytes().to_vec(),
            ),
            (invalid_root, vec![0]),
            (async_root, vec![0]),
        ] {
            assert_eq!(
                classify_point(OBJECT_METHODS_FORMAT, &key, &data)
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
        assert_eq!(
            classify_point("21+consumer-invoke-1", &root_key(""), &[0])
                .unwrap_err()
                .kind,
            StoreErrorKind::UnsupportedFormat
        );
    }
}
