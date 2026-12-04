//! Local Promise.finally captures for native profile 68. Neither a capture
//! nor its header is an independent root.

use pigiron_promise_jobs::ValueId;

use crate::{
    heap::{
        promise_finally::{FinallyCapture, FinallySlots, KEY_PREFIX},
        ObjectId,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaptureKind {
    Wrapper {
        reject: bool,
        callback: ValueId,
        constructor: ValueId,
    },
    Continuation {
        reject: bool,
        original: ValueId,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Capture {
    pub(crate) owner: ObjectId,
    pub(crate) home: u64,
    pub(crate) kind: CaptureKind,
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Capture>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    let Some(owner) = key.key.strip_prefix(KEY_PREFIX) else {
        return Ok(None);
    };
    let owner = ObjectId::read(owner)?;
    let slots = FinallySlots::decode(record)?;
    let kind = match slots.capture {
        FinallyCapture::Wrapper {
            reject,
            callback,
            constructor,
        } => CaptureKind::Wrapper {
            reject,
            callback,
            constructor,
        },
        FinallyCapture::Continuation { reject, original } => {
            CaptureKind::Continuation { reject, original }
        }
    };
    Ok(Some(Capture {
        owner,
        home: slots.home().0,
        kind,
    }))
}

#[cfg(test)]
mod joins;
#[cfg(test)]
pub(crate) use joins::{CaptureUse, Image};

#[cfg(test)]
mod tests;
