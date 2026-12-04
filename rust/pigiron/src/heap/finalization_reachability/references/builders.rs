//! Local inventory facts for saved builders and for-in cursors. Name
//! contents stay in the store. Reverse coordinates never create edges.
use super::super::{enumerations, spreads};
use super::{add_value, LocalFact, LocalNode, Strong};
use crate::{
    heap::{corrupt, for_in::ForInOwner, spread::SpreadOwner, ObjectId},
    store::{PointKey, StoreError},
};
use LocalNode::{Continuation, Object};

pub use spreads::Part as SpreadPart;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnumerationName {
    Snapshot { level: u32 },
    Visit,
    Seen,
}

pub(super) fn decode(
    facts: &mut Vec<LocalFact>,
    key: &PointKey,
    record: &[u8],
) -> Result<bool, StoreError> {
    if let Some(role) = spreads::decode_point(key, record)? {
        match role {
            spreads::Role::Header { id, header } => {
                let (owner, slot) = match header.owner {
                    SpreadOwner::Active => return Err(corrupt("active spread owner")),
                    SpreadOwner::Suspended { frame, slot }
                    | SpreadOwner::AsyncGenerator { frame, slot } => (Continuation(frame), slot),
                    SpreadOwner::Generator { frame, slot } => {
                        (Object(ObjectId::read(&frame.to_be_bytes())?), slot)
                    }
                };
                facts.push(LocalFact::SpreadHeader {
                    id,
                    owner,
                    slot,
                    begin: header.begin,
                    kind: header.kind,
                    next: header.next,
                    entries: header.entries,
                    bytes: header.bytes,
                });
            }
            spreads::Role::Value {
                id,
                part,
                width,
                value,
            } => {
                facts.push(LocalFact::SpreadValue {
                    id,
                    part,
                    bytes: width,
                });
                if let Some(target) = value {
                    facts.push(Strong(LocalNode::SpreadBuilder(id), target.into()));
                }
            }
        }
        return Ok(true);
    }
    let Some(role) = enumerations::decode_point(key, record)? else {
        return Ok(false);
    };
    use enumerations::Role::*;
    let (id, kind, index, name) = match role {
        Cursor { cursor, owner } => {
            let (owner, index) = match owner {
                ForInOwner::Active => return Err(corrupt("active enumeration owner")),
                ForInOwner::Suspended(frame, slot) | ForInOwner::AsyncGenerator(frame, slot) => {
                    (Continuation(frame.0), slot)
                }
                ForInOwner::Generator(object, slot) => (Object(object), slot),
            };
            facts.push(LocalFact::EnumerationOwner {
                id: cursor.id,
                owner,
                index,
            });
            add_value(facts, LocalNode::ForInEnumeration(cursor.id), cursor.object)?;
            return Ok(true);
        }
        Snapshot {
            id,
            level,
            index,
            name,
        } => (id, EnumerationName::Snapshot { level }, index, name),
        Visit { id, index, name } => (id, EnumerationName::Visit, index, name),
        Seen { id, index, name } => (id, EnumerationName::Seen, index, name),
    };
    facts.push(LocalFact::EnumerationName {
        id,
        kind,
        index,
        bytes: name.len(),
    });
    Ok(true)
}
