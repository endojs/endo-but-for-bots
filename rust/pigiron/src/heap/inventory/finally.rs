//! Local records for Promise finally functions.

use super::async_code::FrameView;
use super::{Object, ObjectId, PointEdge, PointRole, ScriptProfile, StoreError, Value};
use crate::heap::{
    compartment, decode_value_for_profile, is_constructor_value, object_key,
    promise_finally::{FinallyCapture, FinallySlots, KEY_PREFIX},
};

pub(super) fn classify(
    key: &[u8],
    record: &[u8],
) -> Result<Option<(PointRole, FinallySlots)>, StoreError> {
    let Some(owner) = key.strip_prefix(KEY_PREFIX) else {
        return Ok(None);
    };
    let owner = ObjectId::read(owner)?;
    let slots = FinallySlots::decode(record)?;
    let mut edges = vec![PointEdge::Compartment(slots.home())];
    match slots.capture {
        FinallyCapture::Wrapper {
            callback,
            constructor,
            ..
        } => {
            edges.push(PointEdge::PromiseValue(callback));
            edges.push(PointEdge::PromiseValue(constructor));
        }
        FinallyCapture::Continuation { original, .. } => {
            edges.push(PointEdge::PromiseValue(original));
        }
    }
    Ok(Some((
        PointRole::PromiseFinallyCapture { owner, edges },
        slots,
    )))
}

pub(super) fn check_constructor(record: &[u8], view: &FrameView<'_>) -> Result<bool, StoreError> {
    let profile = ScriptProfile::ObjectMethods;
    let value = decode_value_for_profile(record, profile)?;
    let object = match value {
        Value::Object(id) => view
            .get(&object_key(id, 1))
            .map(|record| Object::decode(record, true, profile))
            .transpose()?,
        _ => None,
    };
    is_constructor_value(&value, object, profile, |id| {
        view.get(&object_key(id, compartment::CONSTRUCTOR))
    })
}
