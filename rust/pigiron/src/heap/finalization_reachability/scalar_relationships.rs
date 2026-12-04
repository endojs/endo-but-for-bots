//! Indexed ownership and reciprocal registry obligations for native-68 scalars.
//! The index does not keep Symbol spelling or BigInt payload bytes.

use std::{collections::BTreeMap, ops::Bound};

use crate::{
    heap::{bigint_wrapper, corrupt, symbol, DynamicSymbolId, Object, ObjectId},
    store::{PointKey, Space, StoreError},
};

use super::{
    objects::{self, Allocator, Role},
    references::LocalNode,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Symbol(DynamicSymbolId),
    Wrapper(ObjectId),
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    NoEdges,
    SymbolWrapper {
        owner: ObjectId,
        symbol: LocalNode,
    },
    RegisteredSymbol {
        id: DynamicSymbolId,
        text_key: PointKey,
        text_bytes: u64,
    },
}

#[derive(Debug)]
pub(crate) struct RegistryProbe {
    id: DynamicSymbolId,
    key: PointKey,
}

impl RegistryProbe {
    pub(crate) fn key(&self) -> &PointKey {
        &self.key
    }
}

#[derive(Clone, Copy, Default)]
struct Symbol {
    meta: Option<symbol::SymbolMeta>,
    text_bytes: Option<usize>,
    registry_bytes: Option<usize>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Brand {
    Symbol,
    BigInt,
}

#[derive(Clone, Copy)]
enum Slot {
    Symbol(LocalNode),
    BigInt,
}

#[derive(Default)]
struct Wrapper {
    brand: Option<Brand>,
    slot: Option<Slot>,
}

enum Row {
    Symbol(Symbol),
    Wrapper(Wrapper),
}

#[derive(Default)]
pub(crate) struct Image {
    rows: BTreeMap<Key, Row>,
    object_frontier: Option<u64>,
    symbol_frontier: Option<u64>,
}

fn install<T>(slot: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt("duplicate Symbol or scalar wrapper relationship"));
    }
    *slot = Some(value);
    Ok(())
}

impl Image {
    fn symbol(&mut self, id: DynamicSymbolId) -> &mut Symbol {
        match self
            .rows
            .entry(Key::Symbol(id))
            .or_insert_with(|| Row::Symbol(Symbol::default()))
        {
            Row::Symbol(row) => row,
            Row::Wrapper(_) => unreachable!("Symbol key fixes row kind"),
        }
    }

    fn wrapper(&mut self, id: ObjectId) -> &mut Wrapper {
        match self
            .rows
            .entry(Key::Wrapper(id))
            .or_insert_with(|| Row::Wrapper(Wrapper::default()))
        {
            Row::Wrapper(row) => row,
            Row::Symbol(_) => unreachable!("wrapper key fixes row kind"),
        }
    }

    /// Observe one point from this image's logical inventory.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        let address = key.key.as_slice();
        let companion = [
            symbol::META,
            symbol::TEXT,
            symbol::REGISTRY,
            symbol::WRAPPER,
            bigint_wrapper::WRAPPER_PREFIX,
        ]
        .iter()
        .any(|prefix| address.starts_with(prefix));
        if (address == symbol::COUNTER && key.space != Space::Allocation)
            || (companion && key.space != Space::Execution)
        {
            return Err(corrupt("scalar companion in wrong namespace"));
        }
        let candidate = match key.space {
            Space::Allocation => matches!(
                address,
                symbol::COUNTER | crate::heap::OBJECT_ALLOCATION_KEY
            ),
            Space::Heap => {
                address.first() == Some(&1)
                    && matches!(
                        record.first(),
                        Some(&symbol::WRAPPER_TAG | &bigint_wrapper::WRAPPER_TAG)
                    )
            }
            Space::Execution => companion,
            _ => false,
        };
        if !candidate {
            return Ok(false);
        }
        match objects::decode_point(key, record)? {
            Some(Role::Allocation(Allocator::Object, frontier)) => {
                install(&mut self.object_frontier, frontier)?;
                return Ok(false);
            }
            Some(Role::Allocation(Allocator::Symbol, frontier)) => {
                install(&mut self.symbol_frontier, frontier)?;
            }
            Some(Role::SymbolMetadata(id, meta)) => install(&mut self.symbol(id).meta, meta)?,
            Some(Role::SymbolText(id, bytes)) => install(&mut self.symbol(id).text_bytes, bytes)?,
            Some(Role::RegisteredSymbol(id)) => install(
                &mut self.symbol(id).registry_bytes,
                address.len() - symbol::REGISTRY.len(),
            )?,
            Some(Role::Header { owner, brand, .. }) => {
                let brand = match brand {
                    Object::SymbolWrapper => Brand::Symbol,
                    Object::BigIntWrapper => Brand::BigInt,
                    _ => return Err(corrupt("invalid scalar wrapper header")),
                };
                install(&mut self.wrapper(owner).brand, brand)?;
            }
            Some(Role::SymbolWrapper(owner, symbol)) => {
                install(&mut self.wrapper(owner).slot, Slot::Symbol(symbol.into()))?;
            }
            Some(Role::BigIntWrapper(owner)) => {
                install(&mut self.wrapper(owner).slot, Slot::BigInt)?;
            }
            _ => return Err(corrupt("invalid scalar relationship point")),
        }
        Ok(true)
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.rows
            .range((start, Bound::Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    /// Verify Symbol metadata, issuance and its independently addressed companions.
    pub(crate) fn require_symbol(&self, id: DynamicSymbolId) -> Result<(), StoreError> {
        self.symbol_kind(id)?;
        Ok(())
    }

    /// Verify a dynamic Symbol in a weak key, target or unregister-token role.
    pub(crate) fn require_weak_symbol(&self, id: DynamicSymbolId) -> Result<(), StoreError> {
        if self.symbol_kind(id)?.kind == symbol::SymbolKind::Registered {
            return Err(corrupt("registered Symbol cannot be a weak endpoint"));
        }
        Ok(())
    }

    fn symbol_kind(&self, id: DynamicSymbolId) -> Result<symbol::SymbolMeta, StoreError> {
        if self.symbol_frontier.is_none_or(|last| id.get() > last) {
            return Err(corrupt("Symbol metadata outside issued frontier"));
        }
        let Some(Row::Symbol(Symbol {
            meta: Some(meta),
            text_bytes,
            registry_bytes,
        })) = self.rows.get(&Key::Symbol(id))
        else {
            return Err(corrupt("missing Symbol metadata"));
        };
        use symbol::SymbolKind::*;
        match (meta.kind, text_bytes, registry_bytes) {
            (FreshAbsent, None, None) => (),
            (FreshPresent, Some(text), None) if *text == meta.width() => (),
            (Registered, Some(text), Some(registry))
                if *text == meta.width() && *text == *registry =>
            {
                ()
            }
            _ => {
                return Err(corrupt(
                    "Symbol metadata, text or registry width disagreement",
                ))
            }
        }
        Ok(*meta)
    }

    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        match key {
            Key::Symbol(id) => {
                let meta = self.symbol_kind(id)?;
                if meta.kind == symbol::SymbolKind::Registered {
                    return Ok(Joined::RegisteredSymbol {
                        id,
                        text_key: symbol::symbol_text_key(id),
                        text_bytes: meta.width() as u64,
                    });
                }
                Ok(Joined::NoEdges)
            }
            Key::Wrapper(owner) => {
                let issued = u64::from_be_bytes(owner.to_bytes());
                if self.object_frontier.is_none_or(|last| issued > last) {
                    return Err(corrupt("scalar wrapper outside issued frontier"));
                }
                let Some(Row::Wrapper(row)) = self.rows.get(&key) else {
                    return Err(corrupt("missing scalar wrapper"));
                };
                match (row.brand, row.slot) {
                    (Some(Brand::Symbol), Some(Slot::Symbol(symbol))) => {
                        if let LocalNode::DynamicSymbol(id) = symbol {
                            self.require_symbol(id)?;
                        }
                        Ok(Joined::SymbolWrapper { owner, symbol })
                    }
                    (Some(Brand::BigInt), Some(Slot::BigInt)) => Ok(Joined::NoEdges),
                    _ => Err(corrupt(
                        "missing or inconsistent scalar wrapper owner or slot",
                    )),
                }
            }
        }
    }

    /// Derive the exact forward registry address after a bounded reread of
    /// the registered Symbol's text from the same directory.
    pub(crate) fn registry_probe(
        &self,
        id: DynamicSymbolId,
        text: &[u8],
    ) -> Result<RegistryProbe, StoreError> {
        let meta = self.symbol_kind(id)?;
        if meta.kind != symbol::SymbolKind::Registered || text.len() != meta.width() {
            return Err(corrupt("invalid registered Symbol text reread"));
        }
        Ok(RegistryProbe {
            id,
            key: PointKey {
                space: Space::Execution,
                key: [symbol::REGISTRY, text].concat(),
            },
        })
    }

    /// Confirm the eight-byte body from the exact point at `probe.key()`.
    pub(crate) fn verify_registry(
        &self,
        probe: RegistryProbe,
        record: &[u8],
    ) -> Result<LocalNode, StoreError> {
        if DynamicSymbolId::read(record)? != probe.id {
            return Err(corrupt("Symbol registry selects a different identity"));
        }
        Ok(LocalNode::DynamicSymbol(probe.id))
    }
}

#[cfg(test)]
mod tests;
