//! Local reference inspection on native format 68. These facts are
//! provisional until the complete source and all companions have been checked.

use core::num::NonZeroU64;

pub use super::objects::Allocator;
use super::{closures, maps, objects, properties, roots, sets, Identity, PointRole};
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

/// Potential relationships from one record. An entry or cell requires a
/// successful join before its edges can participate in a graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalFact {
    Allocation(Allocator, u64),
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

/// Classify references in a supplied format-68 logical record. An unknown
/// family returns None. Some(empty) denotes a known point without outgoing
/// reference facts. The result establishes no liveness, source completeness,
/// authority to delete, or authority to invoke callbacks.
pub fn local_references(
    key: &PointKey,
    record: &[u8],
) -> Result<Option<Vec<LocalFact>>, StoreError> {
    let mut facts = Vec::new();
    if key.space == crate::store::Space::Execution
        && key.key.starts_with(&pigiron_promise_codec::job_queue_key())
    {
        let queue = pigiron_promise_codec::decode_job_queue(record)
            .map_err(|_| crate::heap::corrupt("invalid Promise queue"))?;
        if key.key != pigiron_promise_codec::job_queue_key() || queue.count != 0 {
            return Err(crate::heap::corrupt("invalid quiescent Promise queue"));
        }
    } else if let Some(role) = super::decode_point(key, record)? {
        weak(&mut facts, role);
    } else if let Some(role) = objects::decode_point(key, record)? {
        object(&mut facts, role);
    } else if let Some(role) = roots::decode_point(key, record)? {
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
