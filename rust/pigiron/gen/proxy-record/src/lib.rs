#![forbid(unsafe_code)]

use core::num::NonZeroU64;
use pigiron_proxy_slots::{ProxyKind, ProxyLinks, ProxySlots, RevokerSlot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectReference<'a> {
    Heap(NonZeroU64),
    Intrinsic(&'a str),
    ByteOut { identity: NonZeroU64, tag: u32 },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProxyRecord<'a> {
    Proxy(ProxySlots<ObjectReference<'a>>),
    Revoker(RevokerSlot<NonZeroU64>),
}

pub const PROXY_TAG: u8 = 0x23;
pub const REVOKER_TAG: u8 = 0x24;
pub const MAX_INTRINSIC_NAME_BYTES: usize = 128;
pub const MAX_REFERENCE_BYTES: usize = 130;
pub const MAX_RECORD_BYTES: usize = 265;

// req: PROXY-RECORD-HEADER-1
fn encode_kind(kind: ProxyKind) -> u8 {
    match kind {
        ProxyKind::NonCallable => 0,
        ProxyKind::Callable => 1,
        ProxyKind::Constructor => 2,
    }
}

// req: PROXY-RECORD-HEADER-1
fn decode_kind(byte: u8) -> Option<ProxyKind> {
    match byte {
        0 => Some(ProxyKind::NonCallable),
        1 => Some(ProxyKind::Callable),
        2 => Some(ProxyKind::Constructor),
        _ => None,
    }
}

// req: PROXY-RECORD-BOUNDS-1, PROXY-RECORD-REFERENCE-1
fn reference_width(reference: ObjectReference<'_>) -> Option<u8> {
    match reference {
        ObjectReference::Heap(_) => Some(9),
        ObjectReference::ByteOut { .. } => Some(14),
        ObjectReference::Intrinsic(name)
            if (1..=MAX_INTRINSIC_NAME_BYTES).contains(&name.len()) =>
        {
            u8::try_from(name.len() + 2).ok()
        }
        ObjectReference::Intrinsic(_) => None,
    }
}

// req: PROXY-RECORD-REFERENCE-1
fn encode_reference(reference: ObjectReference<'_>, out: &mut [u8]) {
    match reference {
        ObjectReference::Heap(identity) => {
            out[0] = 0x06;
            out[1..].copy_from_slice(&identity.get().to_be_bytes());
        }
        ObjectReference::Intrinsic(name) => {
            out[..2].copy_from_slice(&[0x07, 0x11]);
            out[2..].copy_from_slice(name.as_bytes());
        }
        ObjectReference::ByteOut { identity, tag } => {
            out[..2].copy_from_slice(&[0x07, 0x08]);
            out[2..10].copy_from_slice(&identity.get().to_be_bytes());
            out[10..].copy_from_slice(&tag.to_be_bytes());
        }
    }
}

// req: PROXY-RECORD-HEADER-1, PROXY-RECORD-LIVE-1, PROXY-RECORD-REVOKER-1, PROXY-RECORD-BOUNDS-1
pub fn encode(record: &ProxyRecord<'_>, out: &mut [u8]) -> Option<usize> {
    match record {
        ProxyRecord::Proxy(slots) => {
            let kind = encode_kind(slots.kind);
            match slots.links {
                ProxyLinks::Revoked => {
                    out.get_mut(..3)?.copy_from_slice(&[PROXY_TAG, kind, 0]);
                    Some(3)
                }
                ProxyLinks::Live { target, handler } => {
                    let target_width = reference_width(target)?;
                    let handler_width = reference_width(handler)?;
                    let handler_start = 4 + usize::from(target_width);
                    let len = handler_start + 1 + usize::from(handler_width);
                    let out = out.get_mut(..len)?;
                    out[..4].copy_from_slice(&[PROXY_TAG, kind, 1, target_width]);
                    encode_reference(target, &mut out[4..handler_start]);
                    out[handler_start] = handler_width;
                    encode_reference(handler, &mut out[handler_start + 1..]);
                    Some(len)
                }
            }
        }
        ProxyRecord::Revoker(RevokerSlot::Inactive) => {
            out.get_mut(..2)?.copy_from_slice(&[REVOKER_TAG, 0]);
            Some(2)
        }
        ProxyRecord::Revoker(RevokerSlot::Active(identity)) => {
            let out = out.get_mut(..10)?;
            out[..2].copy_from_slice(&[REVOKER_TAG, 1]);
            out[2..].copy_from_slice(&identity.get().to_be_bytes());
            Some(10)
        }
    }
}

fn decode_identity(bytes: &[u8]) -> Option<NonZeroU64> {
    NonZeroU64::new(u64::from_be_bytes(bytes.try_into().ok()?))
}

// req: PROXY-RECORD-REFERENCE-1
fn decode_reference(bytes: &[u8]) -> Option<ObjectReference<'_>> {
    match bytes {
        [0x06, identity @ ..] => Some(ObjectReference::Heap(decode_identity(identity)?)),
        [0x07, 0x08, rest @ ..] if rest.len() == 12 => {
            let identity = decode_identity(&rest[..8])?;
            let tag = u32::from_be_bytes(rest[8..].try_into().ok()?);
            Some(ObjectReference::ByteOut { identity, tag })
        }
        [0x07, 0x11, name @ ..] if (1..=MAX_INTRINSIC_NAME_BYTES).contains(&name.len()) => {
            Some(ObjectReference::Intrinsic(core::str::from_utf8(name).ok()?))
        }
        _ => None,
    }
}

// req: PROXY-RECORD-LIVE-1
fn decode_prefixed_reference(bytes: &[u8]) -> Option<(ObjectReference<'_>, &[u8])> {
    let (&width, rest) = bytes.split_first()?;
    let width = usize::from(width);
    if !(3..=MAX_REFERENCE_BYTES).contains(&width) {
        return None;
    }
    let reference = decode_reference(rest.get(..width)?)?;
    Some((reference, rest.get(width..)?))
}

// req: PROXY-RECORD-HEADER-1, PROXY-RECORD-LIVE-1, PROXY-RECORD-REVOKER-1, PROXY-RECORD-BOUNDS-1
pub fn decode(bytes: &[u8]) -> Option<ProxyRecord<'_>> {
    if !(2..=MAX_RECORD_BYTES).contains(&bytes.len()) {
        return None;
    }
    match bytes {
        [PROXY_TAG, kind, 0] => Some(ProxyRecord::Proxy(ProxySlots {
            kind: decode_kind(*kind)?,
            links: ProxyLinks::Revoked,
        })),
        [PROXY_TAG, kind, 1, rest @ ..] => {
            let kind = decode_kind(*kind)?;
            let (target, rest) = decode_prefixed_reference(rest)?;
            let (handler, rest) = decode_prefixed_reference(rest)?;
            if !rest.is_empty() {
                return None;
            }
            Some(ProxyRecord::Proxy(ProxySlots {
                kind,
                links: ProxyLinks::Live { target, handler },
            }))
        }
        [REVOKER_TAG, 0] => Some(ProxyRecord::Revoker(RevokerSlot::Inactive)),
        [REVOKER_TAG, 1, identity @ ..] => Some(ProxyRecord::Revoker(RevokerSlot::Active(
            decode_identity(identity)?,
        ))),
        _ => None,
    }
}
