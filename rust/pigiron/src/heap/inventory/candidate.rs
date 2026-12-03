//! Local scope and value slot metadata. Ownership and layout remain unverified.

use super::{
    async_slots::reference_edge,
    continuation::{inventory_scope_or_value_slot, InventorySlotPayload},
    incompatible_format, ContinuationId, PointEdge, PointKey, ScriptProfile, Space, StoreError,
    OBJECT_METHODS_FORMAT,
};

pub use super::continuation::AsyncSlotEncoding as AsyncFrameValueEncoding;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AsyncFrameSlotKind {
    Scope,
    Value(AsyncFrameValueEncoding),
}

/// A locally valid point that still requires validation against its actual frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AsyncFrameSlotCandidate {
    pub owner: ContinuationId,
    pub index: u32,
    pub kind: AsyncFrameSlotKind,
    pub edge: Option<PointEdge>,
}

pub(crate) fn classify(
    format: &str,
    key: &PointKey,
    record: &[u8],
) -> Result<Option<AsyncFrameSlotCandidate>, StoreError> {
    if format != OBJECT_METHODS_FORMAT {
        return Err(incompatible_format());
    }
    if key.space != Space::Execution {
        return Ok(None);
    }
    let Some(slot) = inventory_scope_or_value_slot(&key.key, record, ScriptProfile::ObjectMethods)?
    else {
        return Ok(None);
    };
    let (kind, edge) = match slot.payload {
        InventorySlotPayload::Scope(object) => {
            (AsyncFrameSlotKind::Scope, object.map(PointEdge::Object))
        }
        InventorySlotPayload::Value(encoding, value) => {
            (AsyncFrameSlotKind::Value(encoding), reference_edge(&value))
        }
        _ => unreachable!("the codec selected a scope or value slot"),
    };
    Ok(Some(AsyncFrameSlotCandidate {
        owner: slot.frame,
        index: slot.index,
        kind,
        edge,
    }))
}
