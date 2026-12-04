//! Budgeted, committed-source weak point queries for development and conformance.

pub use pigiron_strong_mark::{Binding, Budget, SnapshotId, Work};

use crate::{
    compiler::ScriptProfile,
    heap::{promise::MAX_VALUE_BYTES, weak},
    store::{StoreError, StoreErrorKind},
};

pub use super::memory::MemorySourcePin;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PinProgress {
    Deferred,
    Pinned,
}

/// Weak point range in the committed weak-collections profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WeakPrefix {
    MapMembership,
    MapValue,
    SetMembership,
}

impl WeakPrefix {
    pub(crate) fn byte(self) -> u8 {
        match self {
            Self::MapMembership => weak::MAP_MEMBERSHIP,
            Self::MapValue => weak::MAP_VALUE,
            Self::SetMembership => weak::SET_MEMBERSHIP,
        }
    }

    pub(crate) fn body_bounds(self) -> (usize, usize) {
        match self {
            Self::MapMembership => (weak::MAP_FRAME_BYTES, weak::MAP_FRAME_BYTES),
            Self::MapValue => (1, MAX_VALUE_BYTES),
            Self::SetMembership => (1, 1),
        }
    }
}

/// A weak point with checked key syntax and frames. The forward Map pass
/// carries the canonical Value bytes. The reverse pass reads only its width.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeakPoint {
    pub key: Vec<u8>,
    pub map_value: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WeakPointProgress {
    Deferred,
    End,
    Point(WeakPoint),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PinError {
    Unsupported,
    Stale,
    Corrupt,
    Source(StoreError),
}

impl From<StoreError> for PinError {
    fn from(error: StoreError) -> Self {
        match error.kind {
            StoreErrorKind::UnsupportedFormat => Self::Unsupported,
            StoreErrorKind::Stale => Self::Stale,
            StoreErrorKind::Corrupt => Self::Corrupt,
            _ => Self::Source(error),
        }
    }
}

/// A handle bound to one committed source in the weak-collections profile.
///
/// The caller owns the binding and its lifetime. A successful step returns
/// the least point in the range strictly after the supplied full key. Keep
/// that key as the resume position only after accepting the result. The
/// query checks canonical encodings and reciprocal frames. Referent
/// authentication, owner and identity roles, and group overlays are outside
/// this interface.
///
/// An operation or byte budget of zero returns Deferred without source work.
/// Backends can charge different amounts for opening their read views.
pub trait WeakPointSource {
    fn establish_pin(
        &mut self,
        expected: Binding,
        budget: Budget,
    ) -> (Result<PinProgress, PinError>, Work);

    fn next_weak_point(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, Work);

    fn release(&mut self);
}

pub(crate) const MIN_WEAK_KEY: usize = 12;
pub(crate) const MAX_WEAK_KEY: usize = 139;
const PROFILE: ScriptProfile = ScriptProfile::WeakCollections67;

pub(crate) fn zero(budget: Budget) -> bool {
    budget.record_operations == 0 || budget.logical_bytes == 0
}

pub(crate) fn check_cursor(prefix: WeakPrefix, after: Option<&[u8]>) -> Result<(), PinError> {
    if after.is_some_and(|key| {
        !(MIN_WEAK_KEY..=MAX_WEAK_KEY).contains(&key.len()) || key.first() != Some(&prefix.byte())
    }) {
        return Err(PinError::Corrupt);
    }
    Ok(())
}

pub(crate) fn check_widths(
    prefix: WeakPrefix,
    key_width: usize,
    body_width: usize,
) -> Result<(), PinError> {
    let (minimum, maximum) = prefix.body_bounds();
    if !(MIN_WEAK_KEY..=MAX_WEAK_KEY).contains(&key_width)
        || !(minimum..=maximum).contains(&body_width)
    {
        return Err(PinError::Corrupt);
    }
    Ok(())
}

pub(crate) fn check_point(
    prefix: WeakPrefix,
    mut key: Vec<u8>,
    body_width: usize,
    body: Option<&[u8]>,
    mut companion: impl FnMut(&[u8], usize) -> Result<Option<Vec<u8>>, PinError>,
) -> Result<WeakPointProgress, PinError> {
    let mut read_companion = |key: &mut [u8], companion_prefix, width| {
        key[0] = companion_prefix;
        let result = companion(key, width);
        key[0] = prefix.byte();
        result
    };
    let (_, suffix) = weak::address(&key)?;
    weak::decode_key(PROFILE, suffix)?;

    let map_value = match prefix {
        WeakPrefix::MapMembership => {
            let width = weak::map_width(body.ok_or(PinError::Corrupt)?)? as usize;
            let value = read_companion(&mut key, weak::MAP_VALUE, width)?;
            let Some(value) = value else {
                return Ok(WeakPointProgress::Deferred);
            };
            weak::canonical_payload(PROFILE, &value)?;
            Some(value)
        }
        WeakPrefix::MapValue => {
            let frame = read_companion(&mut key, weak::MAP_MEMBERSHIP, weak::MAP_FRAME_BYTES)?;
            let Some(frame) = frame else {
                return Ok(WeakPointProgress::Deferred);
            };
            if weak::map_width(&frame)? as usize != body_width {
                return Err(PinError::Corrupt);
            }
            None
        }
        WeakPrefix::SetMembership => {
            weak::check_set_frame(body.ok_or(PinError::Corrupt)?)?;
            None
        }
    };

    Ok(WeakPointProgress::Point(WeakPoint { key, map_value }))
}
