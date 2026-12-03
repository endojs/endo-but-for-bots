//! Local scope and value slot metadata. Ownership and layout remain unverified.

use super::{
    async_slots::reference_edge,
    continuation::{inventory_scope_or_value_slot, InventorySlotPayload},
    incompatible_format, ContinuationId, PointEdge, PointKey, ScriptProfile, Space, StoreError,
    Value, OBJECT_METHODS_FORMAT,
};

use crate::store::{
    ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARRAY_PROTOTYPE_TO_STRING_FORMAT,
    STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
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
    let profile = match format {
        OBJECT_METHODS_FORMAT => ScriptProfile::ObjectMethods,
        STRING_FROM_CODE_POINT_FORMAT | STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT => {
            ScriptProfile::StringFromCodePoint55
        }
        ARRAY_PROTOTYPE_TO_STRING_FORMAT
        | ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT => {
            ScriptProfile::ArrayPrototypeToString56
        }
        _ => return Err(incompatible_format()),
    };
    if key.space != Space::Execution {
        return Ok(None);
    }
    let Some(slot) = inventory_scope_or_value_slot(&key.key, record, profile)? else {
        return Ok(None);
    };
    let (kind, edge) = match slot.payload {
        InventorySlotPayload::Scope(object) => {
            (AsyncFrameSlotKind::Scope, object.map(PointEdge::Object))
        }
        InventorySlotPayload::Value(encoding, value) => {
            let edge = match value {
                Value::DynamicSymbol(id) => Some(PointEdge::DynamicSymbol(id)),
                value => reference_edge(&value),
            };
            (AsyncFrameSlotKind::Value(encoding), edge)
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
