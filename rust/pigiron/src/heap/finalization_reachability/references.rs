//! Local reference inspection on native logical records. These facts are
//! provisional until the complete source and all companions have been checked.

use core::num::NonZeroU64;

mod builders;
mod classes;
mod generators;
pub use builders::{EnumerationName, SpreadPart};

use super::{
    async_frames, async_from_sync, closures, combinators, finally, iterators, maps, objects,
    promises, properties, roots, sets, Identity, PointRole, RegistrationProfile,
};
pub use super::{async_frames::ValueEncoding as AsyncValueEncoding, objects::Allocator};
pub use crate::heap::continuation::PendingKind as AsyncCompletion;
use crate::{
    heap::{DynamicSymbolId, Object, ObjectId},
    store::{PointKey, StoreError},
};

/// Typed names in the diagnostic graph. Artifacts retain all 32 digest bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum LocalNode {
    Object(ObjectId),
    DynamicSymbol(DynamicSymbolId),
    WellKnownSymbol(&'static str),
    Intrinsic(&'static str),
    ByteOut { authority: ObjectId, operation: u32 },
    Compartment(u64),
    Artifact([u8; 32]),
    InternalHandler(ObjectId),
    PromiseAll(u64),
    PromiseCombinator(u64),
    AsyncGeneratorDrain(u64),
    PromiseValue(u64),
    PromiseCapability(u64),
    PromiseScript(u64),
    ResolverGate(u64),
    Continuation(u64),
    ForInEnumeration(u64),
    SpreadBuilder(u64),
}

impl From<Identity> for LocalNode {
    fn from(value: Identity) -> Self {
        match value {
            Identity::Object(id) => Self::Object(id),
            Identity::DynamicSymbol(id) => Self::DynamicSymbol(id),
            Identity::WellKnownSymbol(id) => Self::WellKnownSymbol(id.name()),
            Identity::Intrinsic(id) => Self::Intrinsic(id.name()),
            Identity::ByteOut {
                authority,
                operation,
            } => Self::ByteOut {
                authority,
                operation,
            },
        }
    }
}

/// Coordinates of an ordinary async slot, including edge-free values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AsyncSlotKind {
    Scope,
    Value(AsyncValueEncoding),
    Pending,
    ForOf,
    ForIn,
    Pattern,
    Reference,
    Spread,
    Literal,
}

/// Potential relationships from one record. An entry or cell requires a
/// successful join before its edges can participate in a graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalFact {
    Allocation(Allocator, u64),
    GeneratorSlot {
        owner: LocalNode,
        index: u32,
        kind: AsyncSlotKind,
    },
    GeneratorLiteralOwner {
        target: ObjectId,
        owner: LocalNode,
        index: u32,
    },
    GeneratorDelegate {
        owner: LocalNode,
        site_offset: Option<u32>,
        adapted: bool,
    },
    GeneratorIteratorClose {
        owner: LocalNode,
        acquire_offset: u32,
        kind: AsyncCompletion,
    },
    InternalHandlerHeader {
        owner: ObjectId,
        generator: bool,
    },
    AdaptedIterator {
        continuation: u64,
        index: u32,
        acquire_offset: u32,
    },
    AsyncSlot {
        continuation: u64,
        index: u32,
        kind: AsyncSlotKind,
    },
    AsyncIteratorClose {
        continuation: u64,
        acquire_offset: u32,
        kind: AsyncCompletion,
    },
    AsyncLiteralOwner {
        target: ObjectId,
        continuation: u64,
        index: u32,
    },
    // Reverse addresses and scalar dimensions are join evidence only.
    EnumerationOwner {
        id: u64,
        owner: LocalNode,
        index: u32,
    },
    EnumerationName {
        id: u64,
        kind: EnumerationName,
        index: u32,
        bytes: usize,
    },
    SpreadHeader {
        id: u64,
        owner: LocalNode,
        slot: u32,
        begin: u32,
        kind: crate::compiler::SpreadKind,
        next: u32,
        entries: u32,
        bytes: u32,
    },
    SpreadValue {
        id: u64,
        part: SpreadPart,
        bytes: u32,
    },
    BufferPage {
        buffer: ObjectId,
        number: u32,
    },
    BigIntData(ObjectId),
    SymbolMetadata {
        id: DynamicSymbolId,
        registered: bool,
        description_units: Option<u32>,
    },
    SymbolText {
        id: DynamicSymbolId,
        bytes: usize,
    },
    Root(LocalNode),
    Strong(LocalNode, LocalNode),
    WeakMap {
        owner: ObjectId,
        key: LocalNode,
        value: Option<LocalNode>,
    },
    WeakSet {
        owner: ObjectId,
        key: LocalNode,
    },
    Registration {
        owner: ObjectId,
        cell: NonZeroU64,
        target: LocalNode,
        token: Option<LocalNode>,
    },
    Held {
        owner: ObjectId,
        cell: NonZeroU64,
        value: LocalNode,
    },
    Collection {
        owner: ObjectId,
        first: u64,
        next: u64,
        size: u64,
    },
    Entry {
        owner: ObjectId,
        generation: u64,
        ordinal: u64,
        key: Option<LocalNode>,
        value: Option<LocalNode>,
    },
}

use LocalFact::{Root, Strong};
use LocalNode::{Artifact, Compartment, DynamicSymbol, Object as Obj};

fn weak(facts: &mut Vec<LocalFact>, role: PointRole) {
    use PointRole::*;
    match role {
        RegistryState {
            owner,
            realm,
            callback,
        } => {
            facts.push(Strong(Obj(owner), Compartment(realm)));
            facts.push(Strong(Obj(owner), callback.into()));
        }
        WeakMapValue {
            owner, key, value, ..
        } => facts.push(LocalFact::WeakMap {
            owner,
            key: key.into(),
            value: value.map(Into::into),
        }),
        WeakSetMembership { owner, key } => facts.push(LocalFact::WeakSet {
            owner,
            key: key.into(),
        }),
        Registration {
            owner,
            cell,
            target,
            token,
            ..
        } => facts.push(LocalFact::Registration {
            owner,
            cell,
            target: target.into(),
            token: token.map(Into::into),
        }),
        Held {
            owner,
            cell,
            value: Some(value),
            ..
        } => facts.push(LocalFact::Held {
            owner,
            cell,
            value: value.into(),
        }),
        Held { value: None, .. }
        | CellAllocationFloor(_)
        | OwnerHeader { .. }
        | WeakMapMembership { .. }
        | TokenIndex { .. } => {}
    }
}

fn root(facts: &mut Vec<LocalFact>, role: roots::Role) {
    use roots::Role::*;
    match role {
        NamedRoot { value, .. } => facts.extend(value.map(|v| Root(v.into()))),
        GlobalRegistration {
            compartment,
            global,
        } => {
            facts.push(Root(Compartment(compartment)));
            facts.push(Strong(Compartment(compartment), Obj(global)));
        }
        GuestRegistration {
            compartment,
            receiver,
        } => {
            facts.push(Root(Compartment(compartment)));
            facts.push(Strong(Compartment(compartment), Obj(receiver)));
        }
        Receiver {
            receiver,
            compartment,
            global,
        } => {
            facts.push(Strong(Obj(receiver), Compartment(compartment)));
            facts.push(Strong(Obj(receiver), Obj(global)));
        }
        LexicalBinding {
            compartment, value, ..
        } => facts.extend(value.map(|v| Strong(Compartment(compartment), v.into()))),
        CodeGrant { artifact, .. } => facts.push(Root(Artifact(artifact))),
        EndowmentHome {
            authority,
            operation,
            compartment,
        } => {
            let operation = LocalNode::ByteOut {
                authority,
                operation,
            };
            facts.push(Strong(operation, Obj(authority)));
            facts.push(Strong(operation, Compartment(compartment)));
        }
        GlobalIdentityMarker { .. }
        | ConstructorMarker { .. }
        | GuestAllocationFrontier { .. }
        | DeclaredGlobalName { .. }
        | CodeArtifact { .. } => {}
    }
}

fn closure(facts: &mut Vec<LocalFact>, role: closures::Role) {
    use closures::Role::*;
    match role {
        Closure {
            owner,
            artifact,
            compartment,
            global,
            scopes,
            ..
        } => {
            facts.push(Strong(Obj(owner), Artifact(artifact)));
            facts.push(Strong(Obj(owner), Compartment(compartment)));
            facts.push(Strong(Obj(owner), Obj(global)));
            facts.extend(
                scopes
                    .into_iter()
                    .map(|scope| Strong(Obj(owner), Obj(scope))),
            );
        }
        ScopedBinding {
            scope: owner,
            value,
            ..
        }
        | ArrowReceiver { owner, value }
        | ArrowNewTarget {
            owner,
            target: value,
        }
        | BoundReceiver { owner, value }
        | BoundArgument { owner, value, .. } => {
            facts.extend(value.map(|v| Strong(Obj(owner), v.into())))
        }
        MethodHome { owner, home } | DerivedArrow { owner, scope: home } => {
            facts.push(Strong(Obj(owner), Obj(home)));
        }
        DerivedReceiver {
            scope,
            constructor,
            target,
            receiver,
        } => {
            facts.push(Strong(Obj(scope), Obj(constructor)));
            facts.push(Strong(Obj(scope), target.into()));
            facts.extend(receiver.map(|v| Strong(Obj(scope), v.into())));
        }
        BoundTarget { owner, target } => facts.push(Strong(Obj(owner), target.into())),
        BoundHeader { .. } => {}
    }
}

fn property(facts: &mut Vec<LocalFact>, role: properties::Role) {
    use properties::{Descriptor, Role::*};
    match role {
        Property {
            owner,
            symbol_key,
            descriptor,
            ..
        } => {
            let mut edge = |id: Identity| facts.push(Strong(Obj(owner), id.into()));
            if let Some(key) = symbol_key {
                edge(key);
            }
            match descriptor {
                Descriptor::Data {
                    value: Some(value), ..
                } => edge(value),
                Descriptor::Accessor { get, set } => {
                    if let Some(get) = get {
                        edge(get);
                    }
                    if let Some(set) = set {
                        edge(set);
                    }
                }
                Descriptor::Data { value: None, .. } | Descriptor::FunctionMetadata => {}
            }
        }
        Prototype { owner, target } => facts.extend(target.map(|v| Strong(Obj(owner), v.into()))),
        KeyCount { .. }
        | KeySlot { .. }
        | KeyPosition { .. }
        | Enumerable { .. }
        | NonExtensible(_)
        | NonWritableArrayLength(_) => {}
    }
}

fn object(facts: &mut Vec<LocalFact>, role: objects::Role) {
    use objects::{Links, Role::*};
    match role {
        Header {
            owner,
            brand,
            links,
        } => {
            match brand {
                Object::IndexedMap(m) => facts.push(LocalFact::Collection {
                    owner,
                    first: m.first,
                    next: m.next,
                    size: m.size,
                }),
                Object::Set(s) => facts.push(LocalFact::Collection {
                    owner,
                    first: s.first,
                    next: s.next,
                    size: s.size,
                }),
                _ => {}
            }
            match links {
                Links::View(target) | Links::ActiveRevoker(target) => {
                    facts.push(Strong(Obj(owner), Obj(target)))
                }
                Links::LiveProxy { target, handler } => {
                    facts.push(Strong(Obj(owner), target.into()));
                    facts.push(Strong(Obj(owner), handler.into()));
                }
                Links::None => {}
            }
        }
        RegisteredSymbol(id) => facts.push(Root(DynamicSymbol(id))),
        SymbolWrapper(owner, id) => facts.push(Strong(Obj(owner), id.into())),
        Allocation(kind, floor) => facts.push(LocalFact::Allocation(kind, floor)),
        BinaryPage { buffer, number } => facts.push(LocalFact::BufferPage { buffer, number }),
        SymbolMetadata(id, meta) => {
            use crate::heap::symbol::SymbolKind;
            facts.push(LocalFact::SymbolMetadata {
                id,
                registered: meta.kind == SymbolKind::Registered,
                description_units: (meta.kind != SymbolKind::FreshAbsent)
                    .then_some(meta.code_units),
            });
        }
        SymbolText(id, bytes) => facts.push(LocalFact::SymbolText { id, bytes }),
        BigIntWrapper(owner) => facts.push(LocalFact::BigIntData(owner)),
    }
}

// A PromiseId names the corresponding heap object. A stored CallableId
// names a Promise Value slot. Other scheduler namespaces remain distinct.
fn promise(facts: &mut Vec<LocalFact>, role: promises::Role) {
    use pigiron_promise_jobs::{Completion, PromiseId, PromiseState};
    use promises::{Handler, Links, PendingReaction, Role::*};
    use LocalNode::{Continuation, PromiseCapability, PromiseScript, PromiseValue, ResolverGate};
    let object = |id: PromiseId| Obj(ObjectId::from_bytes(id.0.to_be_bytes()));
    match role {
        Queue { .. }
        | Gate { .. }
        | State {
            state: PromiseState::Pending { .. },
            ..
        } => {}
        State {
            promise,
            state: PromiseState::Settled(Completion::Fulfill(value) | Completion::Reject(value)),
        } => facts.push(Strong(object(promise), PromiseValue(value.0))),
        Value { id, value, .. } => {
            facts.extend(value.map(|v| Strong(PromiseValue(id.0), v.into())))
        }
        ScriptAssociation { id, association } => {
            facts.push(Strong(PromiseScript(id.0), Artifact(association.code)));
            facts.push(Strong(
                PromiseScript(id.0),
                Compartment(association.compartment.0),
            ));
        }
        Resolver { owner, slots } => {
            facts.push(Strong(Obj(owner), object(slots.promise)));
            facts.push(Strong(Obj(owner), ResolverGate(slots.gate.0)));
            facts.push(Strong(Obj(owner), Compartment(slots.home.0)));
        }
        Capability { id, links } => {
            let owner = PromiseCapability(id.0);
            let targets = match links {
                Links::Intrinsic {
                    promise,
                    resolve,
                    reject,
                } => [object(promise), Obj(resolve), Obj(reject)],
                Links::Generic {
                    result,
                    resolve,
                    reject,
                } => [
                    PromiseValue(result.0),
                    PromiseValue(resolve.0),
                    PromiseValue(reject.0),
                ],
            };
            facts.extend(targets.map(|target| Strong(owner, target)));
        }
        Reaction {
            promise, reaction, ..
        } => {
            let source = object(promise);
            match reaction {
                PendingReaction::Resume { home, continuation } => {
                    facts.push(Strong(source, Compartment(home.0)));
                    facts.push(Strong(source, Continuation(continuation.0)));
                }
                PendingReaction::Then {
                    fulfilled,
                    rejected,
                } => {
                    for branch in [fulfilled, rejected] {
                        facts.push(Strong(source, Compartment(branch.home.0)));
                        if let Some(handler) = branch.handler {
                            let target = match handler {
                                Handler::Stored(id) => PromiseValue(id.0),
                                Handler::Internal(id) => LocalNode::InternalHandler(id),
                            };
                            facts.push(Strong(source, target));
                        }
                        if let Some(id) = branch.result {
                            facts.push(Strong(source, PromiseCapability(id.0)));
                        }
                    }
                }
            }
        }
    }
}

fn add_value(
    facts: &mut Vec<LocalFact>,
    from: LocalNode,
    value: crate::heap::Value,
) -> Result<(), StoreError> {
    facts.extend(Identity::from_value(value)?.map(|v| Strong(from, v.into())));
    Ok(())
}

pub(super) fn slot_kind(slot: &async_frames::Slot) -> AsyncSlotKind {
    use async_frames::Slot;
    match slot {
        Slot::Scope(_) => AsyncSlotKind::Scope,
        Slot::Value { encoding, .. } => AsyncSlotKind::Value(*encoding),
        Slot::Pending(_) => AsyncSlotKind::Pending,
        Slot::ForOf(_) => AsyncSlotKind::ForOf,
        Slot::ForIn(_) => AsyncSlotKind::ForIn,
        Slot::Pattern(_) => AsyncSlotKind::Pattern,
        Slot::Reference(_) => AsyncSlotKind::Reference,
        Slot::Spread(_) => AsyncSlotKind::Spread,
        Slot::Literal(_) => AsyncSlotKind::Literal,
    }
}

fn slot_edges(
    facts: &mut Vec<LocalFact>,
    from: LocalNode,
    slot: async_frames::Slot,
) -> Result<(), StoreError> {
    use super::super::continuation::{ReferenceBase, SuspendedPattern};
    use async_frames::Slot;
    use LocalNode::{ForInEnumeration, SpreadBuilder};
    match slot {
        Slot::Scope(scope) => facts.extend(scope.map(|id| Strong(from, Obj(id)))),
        Slot::Value { value, .. } => add_value(facts, from, value)?,
        Slot::Pending(record) => {
            if let Some(value) = record.value {
                add_value(facts, from, value)?;
            }
        }
        Slot::ForOf(record) | Slot::Pattern(SuspendedPattern::Open(record)) => {
            add_value(facts, from, record.iterator)?;
            add_value(facts, from, record.next)?;
        }
        Slot::Pattern(SuspendedPattern::Done { .. }) => {}
        Slot::ForIn(record) => facts.push(Strong(from, ForInEnumeration(record.enumeration))),
        Slot::Reference(record) => {
            if let ReferenceBase::Scope(scope) = record.base {
                facts.push(Strong(from, Obj(scope)));
            }
        }
        Slot::Spread(record) => facts.push(Strong(from, SpreadBuilder(record.builder))),
        Slot::Literal(record) => facts.push(Strong(from, Obj(record.target))),
    }
    Ok(())
}

// A suspended ordinary async function is an execution obligation. Its
// Promise need not be reachable from any other root. Generator-owned
// records have distinct addresses and never acquire a root here.
fn async_frame(facts: &mut Vec<LocalFact>, role: async_frames::Role) -> Result<(), StoreError> {
    use async_frames::Role;
    use LocalNode::{Continuation, PromiseCapability};
    match role {
        Role::Root { continuation } => facts.push(Root(Continuation(continuation.0))),
        Role::Frame {
            continuation,
            header,
        } => {
            let from = Continuation(continuation.0);
            let awaited = ObjectId::from_bytes(header.awaited.0.to_be_bytes());
            facts.extend(
                [
                    Artifact(header.artifact),
                    Obj(header.callee),
                    Compartment(header.home.0),
                    Obj(header.global),
                    PromiseCapability(header.result.0),
                    Obj(awaited),
                ]
                .map(|target| Strong(from, target)),
            );
        }
        Role::Slot {
            continuation,
            slot,
            index,
        } => {
            let from = Continuation(continuation.0);
            facts.push(LocalFact::AsyncSlot {
                continuation: continuation.0,
                index,
                kind: slot_kind(&slot),
            });
            slot_edges(facts, from, slot)?;
        }
        Role::IteratorClose {
            continuation,
            value,
            acquire_offset,
            kind,
        } => {
            facts.push(LocalFact::AsyncIteratorClose {
                continuation: continuation.0,
                acquire_offset,
                kind,
            });
            add_value(facts, Continuation(continuation.0), value)?;
        }
        Role::LiteralOwner {
            target,
            continuation,
            index,
        } => {
            facts.push(LocalFact::AsyncLiteralOwner {
                target,
                continuation: continuation.0,
                index,
            });
        }
    }
    Ok(())
}

pub(crate) fn finally_edges(
    capture: finally::Capture,
) -> impl Iterator<Item = (LocalNode, LocalNode)> {
    use finally::CaptureKind::*;
    use LocalNode::PromiseValue;
    let (first, second) = match capture.kind {
        Wrapper {
            callback,
            constructor,
            ..
        } => (callback, Some(constructor)),
        Continuation { original, .. } => (original, None),
    };
    [
        Some(Compartment(capture.home)),
        Some(PromiseValue(first.0)),
        second.map(|id| PromiseValue(id.0)),
    ]
    .into_iter()
    .flatten()
    .map(move |target| (Obj(capture.owner), target))
}

fn adapter(facts: &mut Vec<LocalFact>, role: async_from_sync::Role) -> Result<(), StoreError> {
    use crate::heap::async_from_sync::Capture;
    use async_from_sync::Role::*;
    use LocalNode::{Continuation, InternalHandler, PromiseCapability};
    match role {
        HandlerHeader { owner } => facts.push(LocalFact::InternalHandlerHeader {
            owner,
            generator: false,
        }),
        HandlerCapture { owner, handler } => {
            let from = InternalHandler(owner);
            facts.push(Strong(from, Compartment(handler.home.0)));
            facts.push(Strong(from, PromiseCapability(handler.result.0)));
            if let Capture::Close { iterator } = handler.capture {
                let identity = Identity::from_value(iterator)?
                    .ok_or_else(|| super::corrupt("missing captured iterator identity"))?;
                facts.push(Strong(from, identity.into()));
            }
        }
        AdaptedIterator {
            continuation,
            index,
            acquire_offset,
            iterator,
            next,
        } => {
            facts.push(LocalFact::AsyncSlot {
                continuation,
                index,
                kind: AsyncSlotKind::ForOf,
            });
            facts.push(LocalFact::AdaptedIterator {
                continuation,
                index,
                acquire_offset,
            });
            facts.push(Strong(Continuation(continuation), iterator.into()));
            facts.extend(next.map(|id| Strong(Continuation(continuation), id.into())));
        }
    }
    Ok(())
}

fn combinator(facts: &mut Vec<LocalFact>, role: combinators::Role) {
    use combinators::Role::*;
    use LocalNode::{
        AsyncGeneratorDrain, InternalHandler, PromiseAll, PromiseCombinator, PromiseValue,
    };
    match role {
        Executor {
            owner,
            home,
            resolve,
            reject,
        } => {
            facts.push(Strong(Obj(owner), Compartment(home.0)));
            for cell in resolve.into_iter().chain(reject) {
                facts.push(Strong(Obj(owner), PromiseValue(cell.0)));
            }
        }
        AllAggregate {
            id, home, resolve, ..
        } => {
            facts.push(Strong(PromiseAll(id), Compartment(home.0)));
            facts.push(Strong(PromiseAll(id), PromiseValue(resolve.0)));
        }
        AllElement {
            owner,
            home,
            aggregate,
            ..
        } => {
            facts.push(Strong(Obj(owner), Compartment(home.0)));
            facts.push(Strong(Obj(owner), PromiseAll(aggregate)));
        }
        AllSlot {
            aggregate, value, ..
        } => {
            facts.extend(value.map(|v| Strong(PromiseAll(aggregate), PromiseValue(v.0))));
        }
        Aggregate { id, state } => {
            let from = PromiseCombinator(id);
            facts.push(Strong(from, Compartment(state.home.0)));
            for cell in [state.result, state.resolve, state.reject] {
                facts.push(Strong(from, PromiseValue(cell.0)));
            }
        }
        Element { owner, element } => {
            facts.push(Strong(Obj(owner), Compartment(element.home.0)));
            facts.push(Strong(Obj(owner), PromiseCombinator(element.aggregate)));
        }
        Slot {
            aggregate, slot, ..
        } => {
            facts.extend(
                slot.filled
                    .map(|v| Strong(PromiseCombinator(aggregate), PromiseValue(v.0))),
            );
        }
        DrainHandlerHeader { owner } => facts.push(LocalFact::InternalHandlerHeader {
            owner,
            generator: true,
        }),
        Drain {
            token,
            generator,
            home,
            ..
        } => {
            let drain = AsyncGeneratorDrain(token);
            facts.push(Strong(Obj(generator), drain));
            facts.push(Strong(drain, Obj(generator)));
            facts.push(Strong(drain, Compartment(home.0)));
        }
        DrainHandler {
            owner, token, home, ..
        } => {
            facts.push(Strong(InternalHandler(owner), AsyncGeneratorDrain(token)));
            facts.push(Strong(InternalHandler(owner), Compartment(home.0)));
        }
    }
}

/// Classify references in a supplied format-68 logical record. An unknown
/// family returns None. Some(empty) denotes a known point without outgoing
/// reference facts. The result establishes no liveness, source completeness,
/// authority to delete, or authority to invoke callbacks.
pub fn local_references(
    key: &PointKey,
    record: &[u8],
) -> Result<Option<Vec<LocalFact>>, StoreError> {
    local_references_for(RegistrationProfile::Active, key, record)
}

pub(crate) fn local_references_for(
    profile: RegistrationProfile,
    key: &PointKey,
    record: &[u8],
) -> Result<Option<Vec<LocalFact>>, StoreError> {
    let mut facts = Vec::new();
    if generators::decode(&mut facts, key, record)? {
        return Ok(Some(facts));
    }
    if builders::decode(&mut facts, key, record)? {
        return Ok(Some(facts));
    }
    if let Some(role) = super::templates::decode_point(key, record)? {
        facts.push(Root(Artifact(role.site.artifact)));
        facts.push(Root(Obj(role.cooked)));
    } else if let Some(role) = super::classes::decode_point(key, record)? {
        classes::project(&mut facts, role);
    } else if let Some(role) = async_from_sync::decode_point(key, record)? {
        adapter(&mut facts, role)?;
    } else if let Some(role) = combinators::decode_point(key, record)? {
        combinator(&mut facts, role);
    } else if let Some(role) = async_frames::decode_point(key, record)? {
        async_frame(&mut facts, role)?;
    } else if let Some(capture) = finally::decode_point(key, record)? {
        facts.extend(finally_edges(capture).map(|(from, to)| Strong(from, to)));
    } else if let Some(role) = promises::decode_point(key, record)? {
        promise(&mut facts, role);
    } else if let Some(role) = super::decode_point(key, record)? {
        weak(&mut facts, role);
    } else if let Some(role) = iterators::decode_point(key, record)? {
        use iterators::Role::*;
        match role {
            ArrayCursor { owner, cursor } => {
                facts.extend(cursor.map(|c| Strong(Obj(owner), c.receiver.into())));
            }
            StringCursor { .. }
            | StringSource { .. }
            | StringDataHeader { .. }
            | StringData { .. }
            | BoxedBoolean { .. }
            | BoxedNumber { .. }
            | RegExpHeader { .. }
            | RegExpSource { .. } => {}
        }
    } else if let Some(role) = objects::decode_point(key, record)? {
        object(&mut facts, role);
    } else if let Some(role) = roots::decode_point_for(profile, key, record)? {
        root(&mut facts, role);
    } else if let Some(role) = properties::decode_point(key, record)? {
        property(&mut facts, role);
    } else if let Some(role) = closures::decode_point(key, record)? {
        closure(&mut facts, role);
    } else if let Some(role) = maps::decode_point(key, record)? {
        match role {
            maps::Role::EntryCandidate {
                owner,
                generation,
                ordinal,
                key,
                value,
                ..
            } => facts.push(LocalFact::Entry {
                owner,
                generation,
                ordinal,
                key: key.map(Into::into),
                value: value.map(Into::into),
            }),
            maps::Role::IteratorCursor { owner, cursor } => {
                facts.extend(cursor.map(|c| Strong(Obj(owner), Obj(c.map))))
            }
            maps::Role::Order { .. } | maps::Role::Mask { .. } => {}
        }
    } else if let Some(role) = sets::decode_point(key, record)? {
        match role {
            sets::Role::Member {
                owner,
                generation,
                ordinal,
                candidate,
                ..
            } => facts.push(LocalFact::Entry {
                owner,
                generation,
                ordinal,
                key: candidate.map(Into::into),
                value: None,
            }),
            sets::Role::Iterator { owner, cursor } => {
                facts.extend(cursor.map(|c| Strong(Obj(owner), Obj(c.set))))
            }
            sets::Role::Order { .. } | sets::Role::Mask { .. } => {}
        }
    } else {
        return Ok(None);
    }
    Ok(Some(facts))
}
