//! Physical framing for the native format 68 FinalizationRegistry points.
//!
//! These codecs operate on encoded Values and weak identities. The typed caller
//! validates those encodings under its authenticated manifest and checks identity
//! roles, issuers, and references before using them.

mod publication;
mod roles;
pub(super) use publication::validate_point;

use core::num::NonZeroU64;

use crate::{
    compiler::ScriptProfile,
    store::{Change, FinalizationTokenIndexHit, PointKey, Space, StoreError, StoreGroup},
};

use super::{
    corrupt, object_key, promise::MAX_VALUE_BYTES, u32_record, u64_record,
    value::MAX_REFERENCE_BYTES, weak, Heap, ObjectId, Value,
};

pub(crate) const OWNER_STATE: u8 = 0x1f;
pub(crate) const ACTIVE_CELL: u8 = 0x20;
pub(crate) const HELD: u8 = 0x21;
pub(crate) const TOKEN_INDEX: u8 = 0x22;
pub(crate) const TOKEN_INDEX_MARKER: [u8; 1] = [1];
pub(crate) const ALLOCATION_KEY: &[u8] = b"finalization-cell";

const VERSION: u8 = 1;
const OWNER_HEADER_BYTES: usize = 1 + 8 + 4;
const TOKEN_HEADER_BYTES: usize = 1 + 8 + 1;
pub(crate) const MAX_TARGET_BYTES: usize = MAX_REFERENCE_BYTES;
pub(crate) const MAX_OWNER_STATE_BYTES: usize = OWNER_HEADER_BYTES + MAX_REFERENCE_BYTES;
pub(crate) const MAX_ACTIVE_CELL_BYTES: usize = 1 + 1 + MAX_TARGET_BYTES + 1 + MAX_TARGET_BYTES + 4;
pub(crate) const MAX_TOKEN_INDEX_KEY_BYTES: usize = TOKEN_HEADER_BYTES + MAX_REFERENCE_BYTES + 8;

pub(crate) fn allocation_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: ALLOCATION_KEY.to_vec(),
    }
}

pub(crate) fn decode_cell_id(bytes: &[u8]) -> Result<NonZeroU64, StoreError> {
    NonZeroU64::new(u64_record(bytes)?).ok_or_else(|| corrupt("zero finalization cell ID"))
}

pub(crate) fn next_cell_id(record: Option<&[u8]>) -> Result<NonZeroU64, StoreError> {
    match record {
        None => Ok(NonZeroU64::MIN),
        Some(record) => decode_cell_id(record)?
            .checked_add(1)
            .ok_or_else(|| corrupt("finalization cell IDs exhausted")),
    }
}

pub(crate) fn owner_state_key(owner: ObjectId) -> PointKey {
    object_key(owner, OWNER_STATE)
}

pub(crate) fn decode_owner_state_key(bytes: &[u8]) -> Result<ObjectId, StoreError> {
    match bytes {
        [OWNER_STATE, owner @ ..] => ObjectId::read(owner),
        _ => Err(corrupt("invalid finalization owner state key")),
    }
}

fn with_cell(mut key: PointKey, cell: NonZeroU64) -> PointKey {
    key.key.extend_from_slice(&cell.get().to_be_bytes());
    key
}

pub(crate) fn cell_key(owner: ObjectId, cell: NonZeroU64) -> PointKey {
    with_cell(object_key(owner, ACTIVE_CELL), cell)
}

pub(crate) fn held_key(owner: ObjectId, cell: NonZeroU64) -> PointKey {
    with_cell(object_key(owner, HELD), cell)
}

pub(crate) fn decode_cell_key(
    bytes: &[u8],
    prefix: u8,
) -> Result<(ObjectId, NonZeroU64), StoreError> {
    if !matches!(prefix, ACTIVE_CELL | HELD) || bytes.len() != 17 || bytes[0] != prefix {
        return Err(corrupt("invalid finalization cell key"));
    }
    Ok((ObjectId::read(&bytes[1..9])?, decode_cell_id(&bytes[9..])?))
}

pub(crate) fn decode_token_index_key(
    bytes: &[u8],
) -> Result<(ObjectId, &[u8], NonZeroU64), StoreError> {
    if bytes.first() != Some(&TOKEN_INDEX) {
        return Err(corrupt("invalid finalization token index key"));
    }
    let (owner, suffix) = weak::address(bytes)?;
    let (&width, rest) = suffix
        .split_first()
        .ok_or_else(|| corrupt("short finalization token index"))?;
    let (token, ordinal) = rest
        .split_at_checked(usize::from(width))
        .ok_or_else(|| corrupt("short finalization token identity"))?;
    Ok((owner, token, decode_cell_id(ordinal)?))
}

#[cfg(all(
    any(test, feature = "native-finalization"),
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]
pub(crate) fn callback_width_from_frame(length: usize) -> Result<u32, StoreError> {
    let width = length
        .checked_sub(OWNER_HEADER_BYTES)
        .ok_or_else(|| corrupt("short finalization owner state"))?;
    callback_width(width)
}

fn callback_width(width: usize) -> Result<u32, StoreError> {
    if !(1..=MAX_REFERENCE_BYTES).contains(&width) {
        return Err(corrupt("invalid finalization callback width"));
    }
    Ok(u32::try_from(width).expect("bounded callback width"))
}

pub(crate) fn encode_owner_state(realm: u64, callback: &[u8]) -> Result<Vec<u8>, StoreError> {
    let width = callback_width(callback.len())?;
    let mut bytes = Vec::with_capacity(OWNER_HEADER_BYTES + callback.len());
    bytes.push(VERSION);
    bytes.extend(realm.to_be_bytes());
    bytes.extend(width.to_be_bytes());
    bytes.extend_from_slice(callback);
    Ok(bytes)
}

pub(crate) fn decode_owner_state(record: &[u8]) -> Result<(u64, &[u8]), StoreError> {
    let Some((header, callback)) = record.split_at_checked(OWNER_HEADER_BYTES) else {
        return Err(corrupt("short finalization owner state"));
    };
    if header[0] != VERSION || u32_record(&header[9..])? != callback_width(callback.len())? {
        return Err(corrupt("invalid finalization owner state"));
    }
    Ok((u64_record(&header[1..9])?, callback))
}

fn suffix_width(width: usize) -> Result<u8, StoreError> {
    if !(3..=MAX_TARGET_BYTES).contains(&width) {
        return Err(corrupt("invalid finalization weak identity width"));
    }
    Ok(u8::try_from(width).expect("bounded weak identity width"))
}

fn held_width(width: usize) -> Result<u32, StoreError> {
    if !(1..=MAX_VALUE_BYTES).contains(&width) {
        return Err(corrupt("invalid finalization held width"));
    }
    Ok(u32::try_from(width).expect("bounded held width"))
}

pub(crate) fn decode_held(record: &[u8], width: usize) -> Result<&[u8], StoreError> {
    held_width(width)?;
    if record.len() != width {
        return Err(corrupt("mismatched finalization held width"));
    }
    Ok(record)
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct CellFrame<'a> {
    pub(crate) target: &'a [u8],
    pub(crate) token: Option<&'a [u8]>,
    pub(crate) held_width: usize,
}

impl<'a> CellFrame<'a> {
    pub(crate) fn encode(
        target: &[u8],
        token: Option<&[u8]>,
        width: usize,
    ) -> Result<Vec<u8>, StoreError> {
        let target_width = suffix_width(target.len())?;
        let token_width = token.map_or(Ok(0), |token| suffix_width(token.len()))?;
        let width = held_width(width)?;
        let mut bytes =
            Vec::with_capacity(7 + usize::from(target_width) + usize::from(token_width));
        bytes.extend([VERSION, target_width]);
        bytes.extend_from_slice(target);
        bytes.push(token_width);
        if let Some(token) = token {
            bytes.extend_from_slice(token);
        }
        bytes.extend(width.to_be_bytes());
        Ok(bytes)
    }

    pub(crate) fn decode(record: &'a [u8]) -> Result<Self, StoreError> {
        let [VERSION, target_width, rest @ ..] = record else {
            return Err(corrupt("invalid finalization cell version or width"));
        };
        let target_width = usize::from(*target_width);
        suffix_width(target_width)?;
        let Some((target, [token_width, rest @ ..])) = rest.split_at_checked(target_width) else {
            return Err(corrupt("short finalization cell target"));
        };
        let token_width = usize::from(*token_width);
        let (token, rest) = if token_width == 0 {
            (None, rest)
        } else {
            suffix_width(token_width)?;
            let (token, tail) = rest
                .split_at_checked(token_width)
                .ok_or_else(|| corrupt("short finalization cell token"))?;
            (Some(token), tail)
        };
        let width = u32_record(rest)? as usize;
        held_width(width)?;
        Ok(Self {
            target,
            token,
            held_width: width,
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct TokenRange {
    owner: ObjectId,
    pub(crate) start: PointKey,
    pub(crate) end: PointKey,
}

impl TokenRange {
    pub(crate) fn new(owner: ObjectId, token: &[u8]) -> Result<Self, StoreError> {
        owner
            .nonzero()
            .ok_or_else(|| corrupt("zero finalization token index owner"))?;
        let mut start = object_key(owner, TOKEN_INDEX);
        start.key.push(suffix_width(token.len())?);
        start.key.extend_from_slice(token);

        // The first byte is 0x22, so a finite lexicographic successor exists.
        let mut end = start.clone();
        while end.key.last() == Some(&u8::MAX) {
            end.key.pop();
        }
        *end.key.last_mut().expect("nonempty token prefix") += 1;
        Ok(Self { owner, start, end })
    }

    /// The inclusive lower bound for the first seek.
    pub fn start(&self) -> &PointKey {
        &self.start
    }

    /// The exclusive upper bound for every seek in this range.
    pub fn end(&self) -> &PointKey {
        &self.end
    }

    /// The exclusive lower bound to resume after the given cell.
    pub fn index_key(&self, cell: NonZeroU64) -> PointKey {
        with_cell(self.start.clone(), cell)
    }

    /// The exact byte width of a selected token index key.
    pub fn index_key_width(&self) -> usize {
        self.start.key.len() + size_of::<u64>()
    }

    pub(crate) fn token(&self) -> &[u8] {
        &self.start.key[TOKEN_HEADER_BYTES..]
    }

    pub(crate) fn decode_index(
        &self,
        key: &PointKey,
        marker: &[u8],
        last_issued: NonZeroU64,
    ) -> Result<NonZeroU64, StoreError> {
        if key.space != Space::Heap || marker != TOKEN_INDEX_MARKER {
            return Err(corrupt("invalid finalization token index"));
        }
        let tail = key
            .key
            .strip_prefix(self.start.key.as_slice())
            .ok_or_else(|| corrupt("finalization token index outside selected prefix"))?;
        let cell = decode_cell_id(tail)?;
        if cell > last_issued {
            return Err(corrupt("unissued finalization token index cell"));
        }
        Ok(cell)
    }

    pub(crate) fn deletion_keys(&self, cell: NonZeroU64) -> [PointKey; 3] {
        [
            cell_key(self.owner, cell),
            held_key(self.owner, cell),
            self.index_key(cell),
        ]
    }
}

/// Validate the reached index row after the caller has paid for a match.
/// The registration carries two weak identities. Verify their canonical
/// encoding while the held companion remains entirely on the storage side.
pub(crate) fn validated_token_cell<G: StoreGroup>(
    group: &mut G,
    range: &TokenRange,
    hit: FinalizationTokenIndexHit,
) -> Result<(NonZeroU64, [PointKey; 3]), StoreError> {
    let (cell, keys, record) = read_token_cell(group, range, hit)?;
    check_active_token_cell(group, range, &keys[1], &record)?;
    Ok((cell, keys))
}

pub(super) fn admits_registry(profile: ScriptProfile) -> bool {
    match profile {
        ScriptProfile::FinalizationRegistry68 => true,
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        ScriptProfile::FinalizationRegistry69 => true,
        _ => false,
    }
}

fn registry_profile(format: &str) -> Option<ScriptProfile> {
    match format {
        crate::store::FINALIZATION_CELLS_FORMAT => Some(ScriptProfile::FinalizationRegistry68),
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        crate::store::FINALIZATION_CLEANUP_FORMAT => Some(ScriptProfile::FinalizationRegistry69),
        _ => None,
    }
}

fn read_token_cell<G: StoreGroup>(
    group: &mut G,
    range: &TokenRange,
    hit: FinalizationTokenIndexHit,
) -> Result<(NonZeroU64, [PointKey; 3], Vec<u8>), StoreError> {
    if registry_profile(group.checkpoint_format()).is_none() {
        return Err(crate::store::incompatible_format());
    }
    let issued = group
        .read_bounded(&allocation_key(), size_of::<u64>())?
        .ok_or_else(|| corrupt("missing finalization cell allocator"))?;
    let cell = range.decode_index(&hit.key, &hit.marker, decode_cell_id(&issued)?)?;
    let keys = range.deletion_keys(cell);
    let record = group
        .read_bounded(&keys[0], MAX_ACTIVE_CELL_BYTES)?
        .ok_or_else(|| corrupt("missing finalization token cell"))?;
    Ok((cell, keys, record))
}

fn check_active_token_cell<G: StoreGroup>(
    group: &mut G,
    range: &TokenRange,
    held: &PointKey,
    record: &[u8],
) -> Result<(), StoreError> {
    let frame = CellFrame::decode(record)?;
    if frame.token != Some(range.token()) {
        return Err(corrupt("mismatched finalization cell token"));
    }
    roles::check_identity(group, frame.target)?;
    if frame.target != range.token() {
        roles::check_identity(group, range.token())?;
    }
    if group.read_finalization_held_len(held)? != Some(frame.held_width) {
        return Err(corrupt("mismatched finalization held width"));
    }
    Ok(())
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn finalization_register(
        &mut self,
        owner: ObjectId,
        target: &weak::WeakKey,
        token: Option<&weak::WeakKey>,
        held: &Value,
        charged_width: usize,
    ) -> Result<(), StoreError> {
        let profile = registry_profile(self.group.checkpoint_format())
            .ok_or_else(crate::store::incompatible_format)?;
        let scope = token
            .map(|token| self.finalization_token_range(owner, token))
            .transpose()?;
        let frame = CellFrame::encode(
            target.as_bytes(),
            token.map(weak::WeakKey::as_bytes),
            charged_width,
        )?;
        let held = weak::encode_payload(profile, held)?;
        decode_held(&held, charged_width)?;
        let allocator = allocation_key();
        let last = self.group.read_bounded(&allocator, size_of::<u64>())?;
        let cell = next_cell_id(last.as_deref())?;
        let mut changes = vec![
            Change::Put(allocator, cell.get().to_be_bytes().to_vec()),
            Change::Put(cell_key(owner, cell), frame),
            Change::Put(held_key(owner, cell), held),
        ];
        if let Some(range) = scope {
            changes.push(Change::Put(
                range.index_key(cell),
                TOKEN_INDEX_MARKER.to_vec(),
            ));
        }
        self.stage(&changes)
    }

    pub(crate) fn finalization_token_range(
        &self,
        owner: ObjectId,
        token: &weak::WeakKey,
    ) -> Result<TokenRange, StoreError> {
        TokenRange::new(owner, token.as_bytes())
    }

    pub(crate) fn finalization_seek(
        &mut self,
        range: &TokenRange,
        after: Option<NonZeroU64>,
    ) -> Result<Option<FinalizationTokenIndexHit>, StoreError> {
        self.group.seek_finalization_token(range, after)
    }

    pub(crate) fn finalization_delete(
        &mut self,
        range: &TokenRange,
        hit: FinalizationTokenIndexHit,
    ) -> Result<NonZeroU64, StoreError> {
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        if self.cleanup_index.is_some() {
            return self.delete_with_history(range, hit);
        }
        let (cell, keys) = validated_token_cell(self.group, range, hit)?;
        self.stage(&keys.map(Change::Delete))?;
        Ok(cell)
    }

    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    fn delete_with_history(
        &mut self,
        range: &TokenRange,
        hit: FinalizationTokenIndexHit,
    ) -> Result<NonZeroU64, StoreError> {
        use crate::store::finalization_eligibility::{
            inspect_with, records::ClearedFrame, Cell, GroupReader, Order,
        };

        let (ordinal, keys, record) = read_token_cell(self.group, range, hit)?;
        if record.first() == Some(&VERSION) {
            check_active_token_cell(self.group, range, &keys[1], &record)?;
            self.stage(&keys.map(Change::Delete))?;
            return Ok(ordinal);
        }

        let cleared = ClearedFrame::decode(&record)?;
        if cleared.token != Some(range.token()) {
            return Err(corrupt("mismatched cleared finalization cell token"));
        }
        roles::check_identity(self.group, range.token())?;
        let cell = Cell {
            owner: range
                .owner
                .nonzero()
                .ok_or_else(|| corrupt("zero finalization token owner"))?,
            order: Order {
                clearing_input: cleared.collection,
                ordinal,
            },
        };
        let companions = inspect_with(cell, &mut GroupReader(self.group))?;
        if companions.token.as_ref() != Some(&keys[2]) {
            return Err(corrupt("mismatched cleared finalization token index"));
        }

        // Both mutations belong to the disposable delivery. Its caller
        // discards the index alongside the writer edits on failure.
        self.stage(&companions.into_deletions())?;
        self.consume_eligible(cell)?;
        Ok(ordinal)
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(
    any(test, feature = "native-finalization"),
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]
mod cleanup {
    use super::*;
    use crate::store::finalization_eligibility::{Cell, OwnerRange};

    impl<G: StoreGroup> Heap<'_, G> {
        pub(crate) fn next_eligible(
            &mut self,
            range: OwnerRange,
        ) -> Result<Option<Cell>, StoreError> {
            self.cleanup_index
                .as_deref_mut()
                .ok_or_else(|| corrupt("missing cleanup delivery index"))?
                .next(self.group, range)
        }

        pub(crate) fn consume_eligible(&mut self, cell: Cell) -> Result<(), StoreError> {
            self.cleanup_index
                .as_deref_mut()
                .ok_or_else(|| corrupt("missing cleanup delivery index"))?
                .consumed(self.group, cell)
        }
    }
}
