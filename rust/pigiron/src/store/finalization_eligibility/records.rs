//! Local format-69 cleanup record shapes. The authenticated store verifies
//! pairings and issuance before using any decoded locator.

use core::num::NonZeroU64;

use crate::{
    compiler::ScriptProfile,
    heap::{finalization_cells::MAX_TARGET_BYTES, promise::MAX_VALUE_BYTES, weak},
    store::{problem, PointKey, Space, StoreError, StoreErrorKind},
};

use super::{Cell, Order};

const CLEARED: u8 = 0x02;
const VAT: u8 = 0x23;
const OWNER: u8 = 0x24;
const OWNER_MARKER: [u8; 1] = [0x01];
const FRAME_FIXED_BYTES: usize = 1 + 8 + 1 + 4;

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub struct ClearedFrame<'a> {
    pub collection: NonZeroU64,
    pub token: Option<&'a [u8]>,
    pub held_width: usize,
}

impl<'a> ClearedFrame<'a> {
    pub fn encode(&self) -> Result<Vec<u8>, StoreError> {
        let token_width = self.token.map_or(Ok(0), token_width)?;
        let held_width = held_width(self.held_width)?;
        let mut bytes = Vec::with_capacity(FRAME_FIXED_BYTES + usize::from(token_width));
        bytes.push(CLEARED);
        bytes.extend(self.collection.get().to_be_bytes());
        bytes.push(token_width);
        if let Some(token) = self.token {
            bytes.extend_from_slice(token);
        }
        bytes.extend(held_width.to_be_bytes());
        Ok(bytes)
    }

    pub fn decode(bytes: &'a [u8]) -> Result<Self, StoreError> {
        let [CLEARED, body @ ..] = bytes else {
            return Err(corrupt("invalid cleared finalization frame tag"));
        };
        let Some((collection, [width, tail @ ..])) = body.split_at_checked(8) else {
            return Err(corrupt("short cleared finalization frame"));
        };
        let collection = positive_word(collection, "invalid clearing collection ordinal")?;
        let (token, held) = tail
            .split_at_checked(usize::from(*width))
            .ok_or_else(|| corrupt("short retained finalization token"))?;
        let token = if token.is_empty() {
            None
        } else {
            token_width(token)?;
            Some(token)
        };
        let held = u32::from_be_bytes(
            held.try_into()
                .map_err(|_| corrupt("invalid cleared finalization frame width"))?,
        );
        held_width(held as usize)?;
        Ok(Self {
            collection,
            token,
            held_width: held as usize,
        })
    }
}

pub fn vat_record(cell: Cell) -> (PointKey, Vec<u8>) {
    (
        point(VAT, &cell.order.encode()),
        cell.owner.get().to_be_bytes().to_vec(),
    )
}

pub fn owner_record(cell: Cell) -> (PointKey, Vec<u8>) {
    (
        point(OWNER, &cell.encode_owner_key()),
        OWNER_MARKER.to_vec(),
    )
}

pub fn decode_vat(key: &PointKey, record: &[u8]) -> Result<Cell, StoreError> {
    let order = Order::decode(suffix(key, VAT)?)
        .ok_or_else(|| corrupt("invalid vat cleanup eligibility order"))?;
    let owner = positive_word(record, "invalid vat cleanup eligibility owner")?;
    Ok(Cell { owner, order })
}

pub fn decode_owner(key: &PointKey, record: &[u8]) -> Result<Cell, StoreError> {
    let cell = Cell::decode_owner_key(suffix(key, OWNER)?)
        .ok_or_else(|| corrupt("invalid owner cleanup eligibility locator"))?;
    if record != OWNER_MARKER {
        return Err(corrupt("invalid owner cleanup eligibility marker"));
    }
    Ok(cell)
}

fn point(tag: u8, suffix: &[u8]) -> PointKey {
    let mut key = Vec::with_capacity(1 + suffix.len());
    key.push(tag);
    key.extend_from_slice(suffix);
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn suffix(key: &PointKey, tag: u8) -> Result<&[u8], StoreError> {
    match key.key.split_first() {
        Some((&actual, suffix)) if key.space == Space::Heap && actual == tag => Ok(suffix),
        _ => Err(corrupt("invalid cleanup eligibility key tag or namespace")),
    }
}

fn positive_word(bytes: &[u8], message: &'static str) -> Result<NonZeroU64, StoreError> {
    let word = u64::from_be_bytes(bytes.try_into().map_err(|_| corrupt(message))?);
    NonZeroU64::new(word).ok_or_else(|| corrupt(message))
}

fn token_width(token: &[u8]) -> Result<u8, StoreError> {
    if !(3..=MAX_TARGET_BYTES).contains(&token.len()) {
        return Err(corrupt("invalid retained finalization token width"));
    }
    // Format 68 already uses the v34 manifest and the same weak suffix.
    weak::decode_key(ScriptProfile::FinalizationRegistry68, token)?;
    Ok(u8::try_from(token.len()).expect("bounded retained token width"))
}

fn held_width(width: usize) -> Result<u32, StoreError> {
    if !(1..=MAX_VALUE_BYTES).contains(&width) {
        return Err(corrupt("invalid cleared finalization held width"));
    }
    Ok(u32::try_from(width).expect("bounded cleared held width"))
}

fn corrupt(message: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}
