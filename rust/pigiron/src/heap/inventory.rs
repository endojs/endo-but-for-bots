//! Local roles of selected native history points. This decoder performs no I/O.

mod allocation;
mod async_code;
mod async_slots;
mod candidate;
mod capabilities;
mod enumerations;
mod finally;
mod iterators;
mod map;
mod promises;
mod reachability;

pub(crate) use candidate::classify as classify_scope_or_value_slot;
pub use candidate::{AsyncFrameSlotCandidate, AsyncFrameSlotKind, AsyncFrameValueEncoding};
pub use reachability::{classify_reachability, Reachability};

use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    program_wire::load_for_profile,
    store::{incompatible_format, PointKey, Space, StoreError, OBJECT_METHODS_FORMAT},
    vm::{
        closures::{Closure, CLOSURE_PREFIX},
        Cell,
    },
};
use pigiron_intrinsic_manifest::SymbolId;
use pigiron_promise_codec::ResolverGateId;
use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, ContinuationId, PromiseId, PromiseState, ScriptId,
    ValueId,
};

use super::{
    bound_function, bytes, compartment, continuation, corrupt, decode_value_for_profile,
    method_home,
    promise::MAX_VALUE_BYTES,
    property::{self, OwnProperty, STRING_PROPERTY_PREFIX},
    property_index, u32_record, u64_record, DynamicSymbolId, Native, Object, ObjectId, ObjectKind,
    Uint8View, Value, NAMED_ROOT_PREFIX, OBJECT_ALLOCATION_KEY,
};

/// A reference carried by a classified record. Point existence, agreement with
/// other records, and transitive reachability require separate verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PointEdge {
    Object(ObjectId),
    Endowment { identity: ObjectId, tag: u32 },
    Intrinsic(Native),
    WellKnownSymbol(SymbolId),
    DynamicSymbol(DynamicSymbolId),
    AsyncFrame(PointKey),
    Artifact([u8; 32]),
    Compartment(CompartmentId),
    Capability(CapabilityId),
    ResolverGate(ResolverGateId),
    Promise(PromiseId),
    PromiseValue(ValueId),
    PromiseCallable(CallableId),
    PendingReaction { promise: PromiseId, index: u64 },
    ResumeFrame(ContinuationId),
}

/// Owner of a point whose contents are selected through an incoming identity.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PointOwner {
    Object(ObjectId),
    Compartment(u64),
}

/// A record's local role for the diagnostic's current coverage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PointRole {
    PromiseCapability {
        id: CapabilityId,
        edges: Vec<PointEdge>,
    },
    ResolverSlots {
        owner: ObjectId,
        edges: Vec<PointEdge>,
    },
    ResolverGate(ResolverGateId),
    NamedRoot(Vec<PointEdge>),
    ActiveAsyncRoot(PointEdge),
    /// Fixed references from the header. Slot membership is checked in reachability.
    AsyncFrameHeader(Vec<PointEdge>),
    PromiseState {
        promise: PromiseId,
        state: PromiseState,
    },
    /// Independent scheduler state at a committed empty FIFO.
    PromiseQueue {
        head: u64,
    },
    /// Historical association for a Script that queued work during a delivery.
    PromiseScriptAssociation {
        id: ScriptId,
        artifact: [u8; 32],
        home: CompartmentId,
    },
    PromiseValue {
        id: ValueId,
        edges: Vec<PointEdge>,
    },
    PromiseFinallyCapture {
        owner: ObjectId,
        edges: Vec<PointEdge>,
    },
    PendingReaction {
        promise: PromiseId,
        index: u64,
        edges: Vec<PointEdge>,
    },
    ObjectAllocationFloor(u64),
    PromiseAllocationFloor(u64),
    ForInAllocationFloor(u64),
    SpreadAllocationFloor(u64),
    ForInCursor {
        id: u64,
        edges: Vec<PointEdge>,
    },
    ForInName {
        id: u64,
    },
    OrdinaryObject(ObjectId),
    PlainFunction(ObjectId),
    StringProperty {
        owner: ObjectId,
        edges: Vec<PointEdge>,
    },
    MethodHome {
        callable: ObjectId,
        home: ObjectId,
    },
    ObjectHeader {
        owner: ObjectId,
        kind: ObjectKind,
        edges: Vec<PointEdge>,
    },
    /// One stored page owned by an ArrayBuffer. The payload carries no references.
    BinaryPage {
        owner: ObjectId,
        number: u32,
    },
    /// Local references from Map entries and order points require active
    /// membership before the traversal treats them as strong edges.
    ObjectCompanion {
        owner: ObjectId,
        edges: Vec<PointEdge>,
    },
    GlobalRegistration {
        compartment: u64,
        global: ObjectId,
    },
    GuestRegistration {
        compartment: u64,
        receiver: ObjectId,
    },
    GuestBrand {
        receiver: ObjectId,
        compartment: u64,
        global: ObjectId,
    },
    CompartmentAllocationFrontier(u64),
    OwnedBinding {
        owner: PointOwner,
        edges: Vec<PointEdge>,
    },
    Closure {
        callable: ObjectId,
        artifact: [u8; 32],
        function: u32,
        compartment: u64,
        global: ObjectId,
        scopes: Vec<ObjectId>,
    },
    EndowmentHome {
        identity: ObjectId,
        tag: u32,
        compartment: u64,
    },
    Admission {
        compartment: u64,
        guest: bool,
        source: [u8; 32],
        artifact: [u8; 32],
    },
    Artifact {
        identity: [u8; 32],
        source: [u8; 32],
        functions: usize,
    },
    /// The point has no local role in this diagnostic, including frame-owned slots.
    Unclassified,
}

// Locally decoded metadata used for cross-point checks in reachability.
#[derive(Default)]
struct PointDetails<'a> {
    async_root: Option<ContinuationId>,
    artifact: Option<ScriptProgram>,
    capability: Option<capabilities::Record>,
    enumeration: Option<enumerations::Record<'a>>,
    finally: Option<super::promise_finally::FinallySlots>,
    frame: Option<FrameRecord>,
    frame_companion: Option<async_slots::Companion>,
    arrow_receiver: Option<(ObjectId, Value)>,
    buffer_length: Option<u32>,
    view: Option<Uint8View>,
    map: Option<map::MapRecord<'a>>,
    iterator: Option<iterators::IteratorRecord<'a>>,
    promise: Option<promises::Record>,
}

type InventoryPoint<'a> = (&'a PointKey, PointRole, PointDetails<'a>);

enum FrameRecord {
    Header {
        frame: ContinuationId,
        awaited: PromiseId,
        reaction_index: u64,
        home: CompartmentId,
        result: CapabilityId,
        layout: continuation::FrameLayout,
    },
    Slot(continuation::InventorySlot),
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
    classify_point_impl(format, key, record, None)
}

fn classify_point_impl<'a>(
    format: &str,
    key: &'a PointKey,
    record: &'a [u8],
    details: Option<&mut PointDetails<'a>>,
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
            if let Some(id) = key.key.strip_prefix(b"script-global/") {
                return Ok(PointRole::GlobalRegistration {
                    compartment: u64_record(id)?,
                    global: ObjectId::read(record)?,
                });
            }
            if let Some(id) = key.key.strip_prefix(b"script-guest/") {
                return Ok(PointRole::GuestRegistration {
                    compartment: guest_number(id)?,
                    receiver: ObjectId::read(record)?,
                });
            }
            if let Some(id) = key.key.strip_prefix(b"script-global-identity/") {
                require_marker(record)?;
                return Ok(companion(ObjectId::read(id)?, vec![]));
            }
            if let Some((id, frame)) = continuation::inventory_root_frame(&key.key, record)? {
                if let Some(details) = details {
                    details.async_root = Some(id);
                }
                return Ok(PointRole::ActiveAsyncRoot(PointEdge::AsyncFrame(frame)));
            }
        }
        Space::Allocation if key.key == super::for_in::ALLOCATION => {
            return Ok(PointRole::ForInAllocationFloor(enumerations::nonzero(
                record,
            )?));
        }
        Space::Allocation if key.key == super::spread::SPREAD_COUNTER_KEY => {
            let counter = u64_record(record)?;
            if counter == 0 {
                return Err(corrupt("zero spread allocation floor"));
            }
            return Ok(PointRole::SpreadAllocationFloor(counter));
        }
        Space::Allocation if key.key == OBJECT_ALLOCATION_KEY => {
            return Ok(PointRole::ObjectAllocationFloor(u64_record(record)?));
        }
        Space::Allocation if key.key == super::promise::ALLOCATION_KEY => {
            return Ok(PointRole::PromiseAllocationFloor(u64_record(record)?));
        }
        Space::Allocation if key.key == b"script-compartment" => {
            return Ok(PointRole::CompartmentAllocationFrontier(guest_number(
                record,
            )?));
        }
        Space::Heap => return heap_role(&key.key, record, profile, details),
        Space::Code => {
            let identity = digest(&key.key)?;
            let program = load_for_profile(record, profile)
                .map_err(|_| corrupt("invalid inventory artifact"))?;
            if program.identity() != Some(identity) {
                return Err(corrupt("inventory artifact digest disagrees with its key"));
            }
            let role = PointRole::Artifact {
                identity,
                source: program
                    .source_digest()
                    .ok_or_else(|| corrupt("missing artifact source"))?,
                functions: program.functions().len(),
            };
            if let Some(details) = details {
                details.artifact = Some(program);
            }
            return Ok(role);
        }
        Space::Execution => {
            if let Some((role, enumeration)) = enumerations::classify(&key.key, record, profile)? {
                if let Some(details) = details {
                    details.enumeration = Some(enumeration);
                }
                return Ok(role);
            }
            if let Some((role, capability)) = capabilities::classify(&key.key, record, profile)? {
                if let Some(details) = details {
                    details.capability = Some(capability);
                }
                return Ok(role);
            }
            if let Some((role, slots)) = finally::classify(&key.key, record)? {
                if let Some(details) = details {
                    details.finally = Some(slots);
                }
                return Ok(role);
            }
            if let Some((role, promise)) = promises::classify(&key.key, record, profile)? {
                if let Some(details) = details {
                    details.promise = promise;
                }
                return Ok(role);
            }
            if let Some((frame, header)) =
                continuation::inventory_frame_header(&key.key, record, profile)?
            {
                let continuation::ResumeOwner::PendingReaction(index) = header.owner else {
                    return Err(corrupt("committed async frame has a runnable owner"));
                };
                if let Some(details) = details {
                    details.frame = Some(FrameRecord::Header {
                        frame,
                        awaited: header.awaited,
                        reaction_index: index,
                        home: header.home,
                        result: header.result,
                        layout: header.into(),
                    });
                }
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
            if let Some(id) = key.key.strip_prefix(b"script-arrow-this/") {
                let owner = ObjectId::read(id)?;
                let value = continuation::inventory_value(record, profile)?;
                let edges = async_slots::reference_edge(&value).into_iter().collect();
                if let Some(details) = details {
                    details.arrow_receiver = Some((owner, value));
                }
                return Ok(companion(owner, edges));
            }
            if let Some(details) = details {
                if let Some(slot) = continuation::inventory_slot(&key.key, record, profile)? {
                    details.frame = Some(FrameRecord::Slot(slot));
                    return Ok(PointRole::Unclassified);
                }
                if let Some(companion) = async_slots::classify_companion(&key.key, record, profile)?
                {
                    details.frame_companion = Some(companion);
                    return Ok(PointRole::Unclassified);
                }
            }
            return execution_role(&key.key, record, profile);
        }
        _ => {}
    }
    Ok(PointRole::Unclassified)
}

fn digest(bytes: &[u8]) -> Result<[u8; 32], StoreError> {
    bytes
        .try_into()
        .map_err(|_| corrupt("invalid inventory digest width"))
}

fn guest_number(bytes: &[u8]) -> Result<u64, StoreError> {
    let id = u64_record(bytes)?;
    if id == 0 {
        return Err(corrupt("zero guest compartment number"));
    }
    Ok(id)
}

fn require_marker(record: &[u8]) -> Result<(), StoreError> {
    if record != [1] {
        return Err(corrupt("invalid inventory marker"));
    }
    Ok(())
}

fn companion(owner: ObjectId, edges: Vec<PointEdge>) -> PointRole {
    PointRole::ObjectCompanion { owner, edges }
}

fn property_edges(record: &[u8], profile: ScriptProfile) -> Result<Vec<PointEdge>, StoreError> {
    if record.len() > 2 + MAX_VALUE_BYTES {
        return Err(corrupt("invalid property record length"));
    }
    Ok(match OwnProperty::decode(record, profile)? {
        OwnProperty::Accessor { get, set, .. } => {
            get.into_iter().chain(set).filter_map(value_edge).collect()
        }
        property => property
            .into_data()
            .and_then(value_edge)
            .into_iter()
            .collect(),
    })
}

fn value_edges(record: &[u8], profile: ScriptProfile) -> Result<Vec<PointEdge>, StoreError> {
    if record.len() > MAX_VALUE_BYTES {
        return Err(corrupt("inventory Value exceeds heap bounds"));
    }
    Ok(value_edge(decode_value_for_profile(record, profile)?)
        .into_iter()
        .collect())
}

fn heap_role<'a>(
    key: &'a [u8],
    record: &'a [u8],
    profile: ScriptProfile,
    details: Option<&mut PointDetails<'a>>,
) -> Result<PointRole, StoreError> {
    use property::{
        ARRAY_LENGTH_PREFIX, ENUMERABLE_PREFIX, EXTENSIBILITY_PREFIX, PROTOTYPE_PREFIX,
        SYMBOL_PREFIX,
    };
    let Some((&prefix, rest)) = key.split_first() else {
        return Ok(PointRole::Unclassified);
    };
    if let Some((role, iterator_record)) = iterators::classify(prefix, rest, record, profile)? {
        if let Some(details) = details {
            details.iterator = Some(iterator_record);
        }
        return Ok(role);
    }
    if let Some((role, map_record)) = map::classify(prefix, rest, record, profile)? {
        if let Some(details) = details {
            details.map = Some(map_record);
        }
        return Ok(role);
    }
    if !matches!(
        prefix,
        1 | bytes::PAGE_TAG
            | STRING_PROPERTY_PREFIX
            | 6
            | PROTOTYPE_PREFIX
            | SYMBOL_PREFIX
            | EXTENSIBILITY_PREFIX
            | property_index::COUNT
            | property_index::SLOT
            | property_index::POSITION
            | ARRAY_LENGTH_PREFIX
            | compartment::RECEIVER
            | compartment::CONSTRUCTOR
            | ENUMERABLE_PREFIX
    ) {
        return Ok(PointRole::Unclassified);
    }
    let (id, suffix) = rest
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short inventory heap key"))?;
    let owner = ObjectId::read(id)?;
    match (prefix, suffix) {
        (1, []) => {
            let object = Object::decode(record, true, profile)?;
            let edges = match object {
                Object::Ordinary => return Ok(PointRole::OrdinaryObject(owner)),
                Object::Function => return Ok(PointRole::PlainFunction(owner)),
                Object::Uint8Array(view) => {
                    if let Some(details) = details {
                        details.view = Some(view);
                    }
                    vec![PointEdge::Object(view.buffer)]
                }
                Object::ArrayBuffer(length) => {
                    if let Some(details) = details {
                        details.buffer_length = Some(length);
                    }
                    vec![]
                }
                Object::IndexedMap(metadata) => {
                    if let Some(details) = details {
                        details.map = Some(map::MapRecord::Header(metadata));
                    }
                    vec![]
                }
                Object::MapIterator(_) => {
                    if let Some(details) = details {
                        details.map = Some(map::MapRecord::IteratorHeader);
                    }
                    vec![]
                }
                Object::ArrayIterator(_) | Object::StringIterator | Object::String(_) => {
                    if let Some(details) = details {
                        details.iterator = Some(match object {
                            Object::ArrayIterator(_) => iterators::IteratorRecord::ArrayHeader,
                            Object::StringIterator => iterators::IteratorRecord::StringHeader,
                            Object::String(length) => {
                                iterators::IteratorRecord::StringDataHeader(length)
                            }
                            _ => unreachable!("iterator or StringData header was matched"),
                        });
                    }
                    vec![]
                }
                Object::Array(_)
                | Object::ConstructibleClosure
                | Object::MethodFunction
                | Object::BoundFunction { .. }
                | Object::Promise
                | Object::PromiseFinallyFunction
                | Object::Error(_) => vec![],
                _ => return Err(corrupt("object header outside format 16")),
            };
            Ok(PointRole::ObjectHeader {
                owner,
                kind: object.kind(),
                edges,
            })
        }
        (bytes::PAGE_TAG, number) => {
            let number = u32_record(number)?;
            bytes::check_page_length(record)?;
            Ok(PointRole::BinaryPage { owner, number })
        }
        (STRING_PROPERTY_PREFIX, name) if name.len().is_multiple_of(2) => {
            Ok(PointRole::StringProperty {
                owner,
                edges: property_edges(record, profile)?,
            })
        }
        (6, []) | (SYMBOL_PREFIX, _) => {
            let property_index::OwnKey::Symbol(symbol) =
                property_index::decode_key(&[&[prefix], suffix].concat(), profile)?
            else {
                return Err(corrupt("invalid symbol descriptor key"));
            };
            let mut edges = property_edges(record, profile)?;
            edges.push(PointEdge::WellKnownSymbol(symbol));
            Ok(companion(owner, edges))
        }
        (PROTOTYPE_PREFIX, []) if record.len() <= super::value::MAX_REFERENCE_BYTES => {
            let value = decode_value_for_profile(record, profile)?;
            match value {
                Value::Object(id) | Value::Native(Native::ByteOut { identity: id, .. })
                    if id != owner => {}
                Value::Native(native)
                    if super::value::is_manifest_native_reference(record)
                        && native.intrinsic_identity().is_some() => {}
                Value::Null => {}
                _ => return Err(corrupt("invalid inventory prototype")),
            }
            Ok(companion(owner, value_edge(value).into_iter().collect()))
        }
        (EXTENSIBILITY_PREFIX | ARRAY_LENGTH_PREFIX | compartment::CONSTRUCTOR, []) => {
            require_marker(record)?;
            Ok(companion(owner, vec![]))
        }
        (ENUMERABLE_PREFIX, name) if name.len().is_multiple_of(2) && matches!(record, [0 | 1]) => {
            Ok(companion(owner, vec![]))
        }
        (property_index::COUNT, []) => {
            let (count, next) = record
                .split_at_checked(8)
                .ok_or_else(|| corrupt("short shape header"))?;
            let count = u64_record(count)?;
            if count == 0 || count > u64_record(next)? {
                return Err(corrupt("invalid shape header"));
            }
            Ok(companion(owner, vec![]))
        }
        (property_index::SLOT, position) if record.len() <= property_index::MAX_SLOT_BYTES => {
            u64_record(position)?;
            let (ordinal, suffix) = record
                .split_at_checked(8)
                .ok_or_else(|| corrupt("short shape slot"))?;
            u64_record(ordinal)?;
            property_index::decode_key(suffix, profile)?;
            Ok(companion(owner, vec![]))
        }
        (property_index::POSITION, suffix) => {
            property_index::decode_key(suffix, profile)?;
            u64_record(record)?;
            Ok(companion(owner, vec![]))
        }
        (compartment::RECEIVER, []) => {
            let brand = compartment::GuestCompartment::decode(record)?;
            if owner == brand.global {
                return Err(corrupt("guest receiver is its own global"));
            }
            Ok(PointRole::GuestBrand {
                receiver: owner,
                compartment: brand.id,
                global: brand.global,
            })
        }
        _ => Err(corrupt("invalid inventory heap point")),
    }
}

fn named_owner(key: &[u8]) -> Result<&[u8], StoreError> {
    let (identity, name) = key
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short binding key"))?;
    core::str::from_utf8(name).map_err(|_| corrupt("invalid binding name"))?;
    Ok(identity)
}

fn execution_role(
    key: &[u8],
    record: &[u8],
    profile: ScriptProfile,
) -> Result<PointRole, StoreError> {
    if let Some(id) = key.strip_prefix(CLOSURE_PREFIX) {
        let closure = Closure::decode(record)?;
        return Ok(PointRole::Closure {
            callable: ObjectId::read(id)?,
            artifact: closure.code,
            function: closure.function,
            compartment: closure.compartment,
            global: closure.global,
            scopes: closure.scopes,
        });
    }
    let binding = if let Some(id) = key.strip_prefix(b"script-lexical/") {
        Some(PointOwner::Compartment(u64_record(named_owner(id)?)?))
    } else if let Some(id) = key.strip_prefix(b"script-scope/") {
        Some(PointOwner::Object(ObjectId::read(named_owner(id)?)?))
    } else {
        None
    };
    if let Some(owner) = binding {
        if record.len() > 1 + MAX_VALUE_BYTES {
            return Err(corrupt("oversized binding record"));
        }
        return Ok(PointRole::OwnedBinding {
            owner,
            edges: Cell::decode(record, profile)?
                .value
                .and_then(value_edge)
                .into_iter()
                .collect(),
        });
    }
    if let Some(id) = key.strip_prefix(b"script-function-name/") {
        require_marker(record)?;
        return Ok(PointRole::OwnedBinding {
            owner: PointOwner::Compartment(u64_record(named_owner(id)?)?),
            edges: vec![],
        });
    }
    if let Some(rest) = key.strip_prefix(bound_function::KEY_PREFIX) {
        use bound_function::{ARGUMENT, HEADER, RECEIVER, TARGET};
        let (id, slot) = rest
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short bound key"))?;
        let owner = ObjectId::read(id)?;
        match slot {
            [HEADER] => {
                bound_function::BoundArguments::decode(record)?;
                return Ok(companion(owner, vec![]));
            }
            [TARGET | RECEIVER] | [ARGUMENT, _, _, _, _] if record.len() <= MAX_VALUE_BYTES => {
                if let [ARGUMENT, index @ ..] = slot {
                    if u32_record(index)? >= bound_function::MAX_BOUND_ARGUMENTS {
                        return Err(corrupt("bound argument index exceeds limit"));
                    }
                }
                let value = bound_function::decode_capture(record, profile)?;
                if slot == [TARGET] && !matches!(value, Value::Object(_) | Value::Native(_)) {
                    return Err(corrupt("invalid bound target"));
                }
                return Ok(companion(owner, value_edge(value).into_iter().collect()));
            }
            _ => return Err(corrupt("invalid bound point")),
        }
    }
    if let Some(rest) = key.strip_prefix(b"script-endowment-home/") {
        let (id, tag) = rest
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short endowment key"))?;
        return Ok(PointRole::EndowmentHome {
            identity: ObjectId::read(id)?,
            tag: u32_record(tag)?,
            compartment: u64_record(record)?,
        });
    }
    for (prefix, guest) in [
        (b"admit:".as_slice(), false),
        (b"admit-guest:".as_slice(), true),
    ] {
        if let Some(rest) = key.strip_prefix(prefix) {
            let (id, source) = rest
                .split_at_checked(8)
                .ok_or_else(|| corrupt("short admission key"))?;
            return Ok(PointRole::Admission {
                compartment: if guest {
                    guest_number(id)?
                } else {
                    u64_record(id)?
                },
                guest,
                source: digest(source)?,
                artifact: digest(record)?,
            });
        }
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
    fn unrooted_view_reports_invalid_bounds_without_reaching_its_buffer() {
        let buffer = ObjectId::from_bytes(1_u64.to_be_bytes());
        let buffer_key = object_key(buffer, 1);
        let buffer_record = Object::ArrayBuffer(4).encode();
        let valid_key = object_key(ObjectId::from_bytes(2_u64.to_be_bytes()), 1);
        let invalid_key = object_key(ObjectId::from_bytes(3_u64.to_be_bytes()), 1);
        let view_record = |length| {
            Object::Uint8Array(Uint8View {
                buffer,
                offset: 4,
                length,
            })
            .encode()
        };
        let valid_record = view_record(0);
        let invalid_record = view_record(1);
        let result = classify_reachability(
            OBJECT_METHODS_FORMAT,
            [
                (&valid_key, valid_record.as_slice()),
                (&invalid_key, invalid_record.as_slice()),
                (&buffer_key, buffer_record.as_slice()),
            ],
        )
        .unwrap();
        assert!(result.reached.is_empty());
        assert_eq!(result.unresolved, vec![&invalid_key]);
    }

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
            PointRole::ObjectHeader {
                owner: id,
                kind: ObjectKind::Function,
                edges: vec![]
            },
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
        let value_slot = |id: u64, index: u32| PointKey {
            space: Space::Execution,
            key: [
                b"script-async-value/".as_slice(),
                &id.to_be_bytes(),
                &index.to_be_bytes(),
            ]
            .concat(),
        };
        for (key, data) in [
            (value_slot(0, 0), vec![0]),
            (value_slot(1, 0), vec![1, 0]),
            (value_slot(1, 1), vec![1]),
            (value_slot(1, 2), vec![1, 6, 0]),
        ] {
            assert_eq!(
                classify_point(OBJECT_METHODS_FORMAT, &key, &data).unwrap(),
                PointRole::Unclassified
            );
            assert_eq!(
                classify_point_impl(
                    OBJECT_METHODS_FORMAT,
                    &key,
                    &data,
                    Some(&mut PointDetails::default()),
                )
                .unwrap_err()
                .kind,
                StoreErrorKind::Corrupt
            );
        }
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
