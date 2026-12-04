//! FINREACH-COVERAGE-1: local ordinary async-function root and frame roles.
//!
//! The root marker, header, Promise reaction and owned slots are separate
//! facts until their record addresses and verified suspension site agree.

use pigiron_promise_jobs::ContinuationId;

use super::PROFILE;
use crate::{
    heap::{
        continuation::{
            check_canonical_frame_encoding, close_selector, decode_async_header,
            decode_binding_reference, decode_scope, open_iterator_next_start,
            optional_frame_payload, pending_selector, PendingCompletion, PendingKind, ResumeOwner,
            SuspendedForIn, SuspendedHeader, SuspendedLoop, SuspendedObjectLiteral,
            SuspendedPattern, SuspendedReference, SuspendedSpread, SuspensionId,
            ASYNC_CLOSE_PREFIX, FOR_OF_PREFIX_BYTES, MAX_FOR_OF_LOOPS, PENDING_PREFIX_BYTES,
        },
        corrupt, decode_value_for_profile,
        promise::{nonzero_word, MAX_VALUE_BYTES},
        u32_record, ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
};

const ROOT: &[u8] = b"script-async/";
const FRAME: &[u8] = b"script-async-frame/";
const SLOT: &[u8] = b"script-async-";
pub(super) const LITERAL_OWNER: &[u8] = b"script-object-literal-owner/";

// Absolute codec bounds. The verified site and header impose tighter limits
// for each frame. A locally valid index does not establish membership.
const MAX_SCOPES: u32 = 256 + 1 + 256;
const MAX_VALUE_SLOTS: u32 = 2 + 1_024 + 1_024;
pub(super) const MAX_PENDING: u32 = 256;

#[derive(Clone, Copy)]
pub(super) enum SlotTable {
    Async,
    Generator,
    AsyncGenerator,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueEncoding {
    /// Undefined in a required slot or no value in an optional slot.
    Empty,
    Required,
    PresentOptional,
}

pub(super) enum Slot {
    Scope(Option<ObjectId>),
    Value {
        encoding: ValueEncoding,
        value: Value,
    },
    Pending(PendingCompletion),
    ForOf(SuspendedLoop),
    ForIn(SuspendedForIn),
    Pattern(SuspendedPattern),
    Reference(SuspendedReference),
    Spread(SuspendedSpread),
    Literal(SuspendedObjectLiteral),
}

pub(super) enum Role {
    Root {
        continuation: ContinuationId,
    },
    Frame {
        continuation: ContinuationId,
        header: SuspendedHeader,
    },
    Slot {
        continuation: ContinuationId,
        index: u32,
        slot: Slot,
    },
    IteratorClose {
        continuation: ContinuationId,
        acquire_offset: u32,
        kind: PendingKind,
        value: Value,
    },
    LiteralOwner {
        target: ObjectId,
        continuation: ContinuationId,
        index: u32,
    },
}

pub(super) fn value(bytes: &[u8]) -> Result<Value, StoreError> {
    if bytes.len() > MAX_VALUE_BYTES {
        return Err(corrupt("async frame Value exceeds bounds"));
    }
    decode_value_for_profile(bytes, PROFILE)
}

fn slot_value(owner: SuspensionId, bytes: &[u8]) -> Result<Value, StoreError> {
    let value = value(bytes)?;
    if matches!(owner, SuspensionId::AsyncGenerator(_)) {
        check_canonical_frame_encoding(&value, bytes)?;
    }
    Ok(value)
}

fn value_slot(owner: SuspensionId, index: u32, record: &[u8]) -> Result<Slot, StoreError> {
    let (encoding, bytes) = match record {
        [0] => (ValueEncoding::Empty, record),
        [1, value @ ..] if !value.is_empty() => (ValueEncoding::PresentOptional, value),
        _ => (ValueEncoding::Required, record),
    };
    if matches!(
        (index, encoding),
        (0, ValueEncoding::PresentOptional) | (1, ValueEncoding::Required)
    ) {
        return Err(corrupt("wrong encoding for fixed async frame value slot"));
    }
    Ok(Slot::Value {
        encoding,
        value: slot_value(owner, bytes)?,
    })
}

fn offset(record: &[u8]) -> Result<u32, StoreError> {
    u32_record(
        record
            .get(..4)
            .ok_or_else(|| corrupt("missing async slot offset"))?,
    )
}

pub(super) fn open_iterator(
    record: &[u8],
    allow_adaptor: bool,
    canonical: bool,
) -> Result<SuspendedLoop, StoreError> {
    let acquire_offset = offset(record)?;
    let next_start = open_iterator_next_start(record, acquire_offset, allow_adaptor)?;
    let iterator_bytes = &record[FOR_OF_PREFIX_BYTES..next_start];
    let next_bytes = &record[next_start..];
    let iterator = value(iterator_bytes)?;
    let next = value(next_bytes)?;
    if !matches!(iterator, Value::Object(_) | Value::Native(_)) {
        return Err(corrupt("async frame iterator is not an object"));
    }
    let adapted = record[4] == 1;
    // The verified for-await site enforces canonical Value encoding for both
    // native async iterators and adapted sync iterators. A for-of frame has
    // the same local encoding when its adaptor bit is clear.
    if canonical || adapted {
        check_canonical_frame_encoding(&iterator, iterator_bytes)?;
        check_canonical_frame_encoding(&next, next_bytes)?;
    }
    Ok(SuspendedLoop {
        acquire_offset,
        adapted,
        iterator,
        next,
    })
}

pub(super) fn decode_slot(
    table: SlotTable,
    family: &[u8],
    record: &[u8],
) -> Result<Option<(SuspensionId, u32, Slot)>, StoreError> {
    let Some((tag, limit, address)) = [
        (b"scope/".as_slice(), MAX_SCOPES),
        (b"value/", MAX_VALUE_SLOTS),
        (b"pending/", MAX_PENDING),
        (b"for-of/", MAX_FOR_OF_LOOPS),
        (b"for-in/", MAX_FOR_OF_LOOPS),
        (b"binding-iterator/", MAX_PENDING),
        (b"binding-reference/", MAX_PENDING),
        (b"spread/", MAX_PENDING),
        (b"object-literal/", MAX_PENDING),
    ]
    .into_iter()
    .find_map(|(tag, limit)| {
        family
            .strip_prefix(tag)
            .map(|address| (tag, limit, address))
    }) else {
        return Ok(None);
    };
    let (id, index) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("truncated async slot key"))?;
    let owner = match table {
        SlotTable::Async => SuspensionId::Async(ContinuationId(nonzero_word(id)?)),
        SlotTable::Generator => SuspensionId::Generator(ObjectId::read(id)?),
        SlotTable::AsyncGenerator => {
            SuspensionId::AsyncGenerator(ContinuationId(nonzero_word(id)?))
        }
    };
    let index = u32_record(index)?;
    if index >= limit {
        return Err(corrupt("async slot index exceeds its codec bound"));
    }
    let slot = match tag {
        b"scope/" => Slot::Scope(decode_scope(record)?),
        b"value/" => value_slot(owner, index, record)?,
        b"pending/" => {
            let (region, kind) = pending_selector(record)?;
            let pending = PendingCompletion {
                region,
                kind,
                value: optional_frame_payload(&record[PENDING_PREFIX_BYTES..])?
                    .map(|bytes| slot_value(owner, bytes))
                    .transpose()?,
            };
            pending.validate()?;
            Slot::Pending(pending)
        }
        b"for-of/" => Slot::ForOf(open_iterator(
            record,
            !matches!(owner, SuspensionId::Generator(_)) && PROFILE.supports_async_iteration(),
            false,
        )?),
        b"for-in/" => Slot::ForIn(SuspendedForIn::decode(record)?),
        b"binding-iterator/" => Slot::Pattern(if matches!(record, [_, _, _, _, 1]) {
            SuspendedPattern::Done {
                acquire_offset: offset(record)?,
            }
        } else {
            SuspendedPattern::Open(open_iterator(record, false, false)?)
        }),
        b"binding-reference/" => {
            let resolve_offset = offset(record)?;
            Slot::Reference(SuspendedReference {
                resolve_offset,
                base: decode_binding_reference(record, resolve_offset, owner, PROFILE)?,
            })
        }
        b"spread/" => Slot::Spread(SuspendedSpread::decode(record)?),
        b"object-literal/" => Slot::Literal(SuspendedObjectLiteral::decode(record)?),
        _ => unreachable!("checked ordinary async slot family"),
    };
    Ok(Some((owner, index, slot)))
}

pub(super) fn decode_close(record: &[u8]) -> Result<(u32, PendingKind, Value), StoreError> {
    let (acquire_offset, kind) = close_selector(record)?;
    let bytes = &record[PENDING_PREFIX_BYTES + 1..];
    let value = value(bytes)?;
    check_canonical_frame_encoding(&value, bytes)?;
    Ok((acquire_offset, kind, value))
}

fn literal_owner(target: &[u8], record: &[u8]) -> Result<Option<Role>, StoreError> {
    let target = ObjectId::read(target)?;
    if record.len() == 13 && matches!(record[0], 1 | 2) {
        // The generator and async-generator writers add a discriminator.
        // Their owners belong to those tranches.
        return Ok(None);
    }
    let (frame, index) = record
        .split_at_checked(8)
        .ok_or_else(|| corrupt("truncated async object-literal reverse owner"))?;
    let continuation = ContinuationId(nonzero_word(frame)?);
    let index = u32_record(index)?;
    if index >= MAX_PENDING {
        return Err(corrupt(
            "async object-literal reverse owner index exceeds bounds",
        ));
    }
    Ok(Some(Role::LiteralOwner {
        target,
        continuation,
        index,
    }))
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    let address = key.key.as_slice();
    if key.space == Space::Root {
        let Some(id) = address.strip_prefix(ROOT) else {
            return Ok(None);
        };
        let continuation = ContinuationId(nonzero_word(id)?);
        if record != [1] {
            return Err(corrupt("invalid async execution root marker"));
        }
        return Ok(Some(Role::Root { continuation }));
    }
    if key.space != Space::Execution {
        return Ok(None);
    }
    if let Some(id) = address.strip_prefix(FRAME) {
        let continuation = ContinuationId(nonzero_word(id)?);
        let header = decode_async_header(record, PROFILE)?;
        if !matches!(header.owner, ResumeOwner::PendingReaction(_)) {
            return Err(corrupt("runnable async frame at quiescence"));
        }
        return Ok(Some(Role::Frame {
            continuation,
            header,
        }));
    }
    if let Some(id) = address.strip_prefix(ASYNC_CLOSE_PREFIX) {
        let continuation = ContinuationId(nonzero_word(id)?);
        let (acquire_offset, kind, value) = decode_close(record)?;
        return Ok(Some(Role::IteratorClose {
            continuation,
            acquire_offset,
            kind,
            value,
        }));
    }
    if let Some(target) = address.strip_prefix(LITERAL_OWNER) {
        return literal_owner(target, record);
    }
    if let Some(family) = address.strip_prefix(SLOT) {
        return Ok(
            decode_slot(SlotTable::Async, family, record)?.map(|(owner, index, slot)| {
                let SuspensionId::Async(continuation) = owner else {
                    unreachable!("ordinary async table supplies ordinary frame identities");
                };
                Role::Slot {
                    continuation,
                    index,
                    slot,
                }
            }),
        );
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
