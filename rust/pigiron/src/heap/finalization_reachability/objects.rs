//! FINREACH-COVERAGE-1: local headers, issuance floors and scalar companions.
//! A header preserves its raw brand. Callable and ordinary guest behavior
//! alone cannot distinguish the families that own different companions.

use pigiron_proxy_record::{ObjectReference, ProxyRecord};
use pigiron_proxy_slots::{ProxyLinks, RevokerSlot};

use super::{Identity, PROFILE};
use crate::{
    heap::{
        bigint_wrapper, bytes, corrupt, decode_admitted_object, for_in, promise, proxy, spread,
        symbol, u32_record, u64_record, DynamicSymbolId, Object, ObjectId, Value, MAX_STRING_UNITS,
        OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Links {
    None,
    View(ObjectId),
    LiveProxy { target: Identity, handler: Identity },
    ActiveRevoker(ObjectId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Allocator {
    Object,
    Promise,
    Spread,
    ForIn,
    Symbol,
}

pub(super) enum Role {
    Header {
        owner: ObjectId,
        brand: Object,
        links: Links,
    },
    Allocation(Allocator, u64),
    BinaryPage {
        buffer: ObjectId,
        number: u32,
    },
    SymbolMetadata(DynamicSymbolId, symbol::SymbolMeta),
    SymbolText(DynamicSymbolId, usize),
    RegisteredSymbol(DynamicSymbolId),
    SymbolWrapper(ObjectId, Identity),
    BigIntWrapper(ObjectId),
}

fn reference(raw: ObjectReference<'_>) -> Result<Identity, StoreError> {
    match raw {
        ObjectReference::Heap(id) => Ok(Identity::Object(id.into())),
        ObjectReference::ByteOut { identity, tag } => Ok(Identity::ByteOut {
            authority: identity.into(),
            operation: tag,
        }),
        ObjectReference::Intrinsic(name) => {
            let native = proxy::intrinsic_reference(PROFILE, name)?;
            Identity::from_value(Value::Native(native))?
                .ok_or_else(|| corrupt("Proxy reference lacks an intrinsic identity"))
        }
    }
}

fn header(key: &[u8], record: &[u8]) -> Result<Option<Role>, StoreError> {
    let owner = ObjectId::read(key)?;
    let brand = decode_admitted_object(record, PROFILE)?;
    // Match the concrete object exhaustively so new reference-bearing
    // variants require classification. Companion edges are decoded separately.
    let links = match brand {
        Object::WeakMap | Object::WeakSet | Object::FinalizationRegistry => return Ok(None),
        Object::Map { .. } => return Err(corrupt("legacy Map in native inventory")),
        Object::Uint8Array(view) => Links::View(view.buffer),
        Object::Proxy(_) | Object::ProxyRevoker => match proxy::decode(record)? {
            ProxyRecord::Proxy(slots) => match slots.links {
                ProxyLinks::Revoked => Links::None,
                ProxyLinks::Live { target, handler } => Links::LiveProxy {
                    target: reference(target)?,
                    handler: reference(handler)?,
                },
            },
            ProxyRecord::Revoker(RevokerSlot::Active(id)) => Links::ActiveRevoker(id.into()),
            ProxyRecord::Revoker(RevokerSlot::Inactive) => Links::None,
        },
        Object::Ordinary
        | Object::Arguments
        | Object::DerivedScope
        | Object::SymbolWrapper
        | Object::BigIntWrapper
        | Object::BoxedScalar(_)
        | Object::IndexedMap(_)
        | Object::Set(_)
        | Object::Array(_)
        | Object::Function
        | Object::PromiseFinallyFunction
        | Object::PromiseCombinatorElement
        | Object::ConstructibleClosure
        | Object::MethodFunction
        | Object::BoundFunction { .. }
        | Object::ArrayBuffer(_)
        | Object::Promise
        | Object::Error(_)
        | Object::String(_)
        | Object::ArrayIterator(_)
        | Object::MapIterator(_)
        | Object::SetIterator(_)
        | Object::StringIterator
        | Object::Generator(_)
        | Object::AsyncGenerator
        | Object::RegExp => Links::None,
    };
    Ok(Some(Role::Header {
        owner,
        brand,
        links,
    }))
}

fn text_width(bytes: &[u8]) -> Result<usize, StoreError> {
    if bytes.len() % 2 != 0 || bytes.len() > MAX_STRING_UNITS * 2 {
        return Err(corrupt("invalid Symbol text width"));
    }
    Ok(bytes.len())
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    let address = key.key.as_slice();
    let role = match key.space {
        Space::Heap => match address {
            [1, id @ ..] => return header(id, record),
            [bytes::PAGE_TAG, rest @ ..] => {
                let (owner, page) = rest
                    .split_at_checked(8)
                    .ok_or_else(|| corrupt("short buffer page key"))?;
                let buffer = ObjectId::read(owner)?;
                let number = u32_record(page)?;
                number
                    .checked_mul(bytes::PAGE_BYTES)
                    .ok_or_else(|| corrupt("buffer page outside native byte address space"))?;
                bytes::check_page_length(record)?;
                Role::BinaryPage { buffer, number }
            }
            _ => return Ok(None),
        },
        Space::Execution => {
            if let Some(id) = address.strip_prefix(symbol::META) {
                Role::SymbolMetadata(
                    DynamicSymbolId::read(id)?,
                    symbol::SymbolMeta::decode(record)?,
                )
            } else if let Some(id) = address.strip_prefix(symbol::TEXT) {
                Role::SymbolText(DynamicSymbolId::read(id)?, text_width(record)?)
            } else if let Some(text) = address.strip_prefix(symbol::REGISTRY) {
                text_width(text)?;
                Role::RegisteredSymbol(DynamicSymbolId::read(record)?)
            } else if let Some(id) = address.strip_prefix(symbol::WRAPPER) {
                let symbol = symbol::wrapper_slot(record, PROFILE)?;
                Role::SymbolWrapper(
                    ObjectId::read(id)?,
                    Identity::from_value(symbol)?
                        .ok_or_else(|| corrupt("missing SymbolData identity"))?,
                )
            } else if let Some(id) = address.strip_prefix(bigint_wrapper::WRAPPER_PREFIX) {
                bigint_wrapper::validate_slot(record)?;
                Role::BigIntWrapper(ObjectId::read(id)?)
            } else {
                return Ok(None);
            }
        }
        Space::Allocation => {
            let family = match address {
                OBJECT_ALLOCATION_KEY => Allocator::Object,
                promise::ALLOCATION_KEY => Allocator::Promise,
                for_in::ALLOCATION => Allocator::ForIn,
                spread::SPREAD_COUNTER_KEY => Allocator::Spread,
                symbol::COUNTER => Allocator::Symbol,
                _ => return Ok(None),
            };
            let floor = u64_record(record)?;
            if floor == 0
                && matches!(
                    family,
                    Allocator::Symbol | Allocator::Spread | Allocator::ForIn
                )
            {
                return Err(corrupt("invalid zero allocation floor"));
            }
            Role::Allocation(family, floor)
        }
        _ => return Ok(None),
    };
    Ok(Some(role))
}

#[cfg(test)]
mod tests;
