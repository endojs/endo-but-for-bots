//! FINREACH-COVERAGE-1: verified Realm template sites and their frozen Arrays.
//!
//! The exact site selects its Code and cooked Array as retained Realm state.
//! The cooked Array's own raw descriptor retains the raw Array. No path from
//! an array or a compartment invents a site or grants Code execution.

use crate::{
    heap::{corrupt, u32_record, ObjectId},
    store::{PointKey, Space, StoreError},
};

const SITE_PREFIX: &[u8] = b"script-template-site/";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Site {
    pub(crate) artifact: [u8; 32],
    pub(crate) function: u32,
    pub(crate) offset: u32,
}

pub(super) struct Role {
    pub(super) site: Site,
    pub(super) cooked: ObjectId,
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    let Some(suffix) = key.key.strip_prefix(SITE_PREFIX) else {
        return Ok(None);
    };
    if key.space != Space::Execution {
        return Err(corrupt("template site outside its Execution namespace"));
    }
    let bytes: &[u8; 40] = suffix
        .try_into()
        .map_err(|_| corrupt("invalid template site address width"))?;
    Ok(Some(Role {
        site: Site {
            artifact: bytes[..32].try_into().expect("template artifact width"),
            function: u32_record(&bytes[32..36])?,
            offset: u32_record(&bytes[36..])?,
        },
        cooked: ObjectId::read(record)?,
    }))
}

#[cfg(test)]
mod joined;
#[cfg(test)]
pub(crate) use joined::{Image, Joined, Key};

#[cfg(test)]
mod tests;
