//! Native-68 Proxy and revoker joins over one caller-owned logical inventory.
//! These checks use persisted brands and authority records without dispatching
//! a guest operation or invoking a trap.

use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Unbounded},
};

use pigiron_proxy_slots::ProxyKind;

use crate::{
    heap::{
        arrow_new_target::is_manifest_constructor,
        async_from_sync, async_generators, bound_function, compartment, corrupt,
        finalization_cells, method_home, promise, promise_finally,
        property::{
            DYNAMIC_SYMBOL_PREFIX, ENUMERABLE_PREFIX, EXTENSIBILITY_PREFIX, PROTOTYPE_PREFIX,
            STRING_PROPERTY_PREFIX, SYMBOL_PREFIX,
        },
        property_index::{COUNT, POSITION, SLOT},
        regexp, u64_record, Native, Object, ObjectId, OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
    vm::closures::{ARROW_RECEIVER_PREFIX, CLOSURE_PREFIX},
};

use super::{
    authority,
    objects::{self, Links, Role},
    properties,
    references::LocalNode,
    Identity, PROFILE,
};

pub(crate) type Key = ObjectId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    Proxy {
        owner: ObjectId,
        kind: ProxyKind,
        links: Option<(LocalNode, LocalNode)>,
    },
    Revoker {
        owner: ObjectId,
        proxy: Option<ObjectId>,
    },
}

impl Joined {
    pub(crate) fn edges(self) -> impl Iterator<Item = (LocalNode, LocalNode)> {
        let (owner, targets) = match self {
            Self::Proxy { owner, links, .. } => (
                owner,
                links.map_or([None, None], |(target, handler)| {
                    [Some(target), Some(handler)]
                }),
            ),
            Self::Revoker { owner, proxy } => (owner, [proxy.map(LocalNode::Object), None]),
        };
        targets
            .into_iter()
            .flatten()
            .map(move |target| (LocalNode::Object(owner), target))
    }
}

#[derive(Clone, Copy)]
enum Header {
    Proxy {
        kind: ProxyKind,
        links: Option<(Identity, Identity)>,
    },
    Revoker(Option<ObjectId>),
    Function,
    Callable,
    Constructor,
    NonCallable,
}

#[derive(Default)]
struct HeapCompanions {
    incompatible: bool,
    descriptors: u64,
    slots: u64,
    positions: u64,
    shape: Option<u64>,
    prototype: Option<Option<Identity>>,
}

impl HeapCompanions {
    fn observe(&mut self, prefix: u8, suffix: &[u8], record: &[u8]) -> Result<(), StoreError> {
        match prefix {
            STRING_PROPERTY_PREFIX | SYMBOL_PREFIX | DYNAMIC_SYMBOL_PREFIX => self.descriptors += 1,
            6 if suffix.is_empty() => self.descriptors += 1,
            SLOT if suffix.len() == 8 => self.slots += 1,
            POSITION => self.positions += 1,
            COUNT if suffix.is_empty() && record.len() == 16 => {
                let count = u64_record(&record[..8])?;
                let next = u64_record(&record[8..])?;
                if self.shape.is_some() {
                    return Err(corrupt(
                        "duplicate own-key count in Proxy relationship view",
                    ));
                }
                self.shape = Some(count);
                self.incompatible |= count == 0 || count > next;
            }
            ENUMERABLE_PREFIX => (),
            PROTOTYPE_PREFIX if suffix.is_empty() => (),
            EXTENSIBILITY_PREFIX if suffix.is_empty() && record == [1] => (),
            _ => self.incompatible = true,
        }
        Ok(())
    }

    fn verify_revoker(&self) -> Result<(), StoreError> {
        if self.incompatible {
            return Err(corrupt("incompatible revoker heap companion"));
        }
        if self.descriptors != self.slots
            || self.slots != self.positions
            || self.positions != self.shape.unwrap_or(0)
        {
            return Err(corrupt(
                "revoker property index disagrees with descriptor count",
            ));
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Image {
    frontier: Option<u64>,
    headers: BTreeMap<ObjectId, Header>,
    keys: BTreeSet<Key>,
    active_revokers: BTreeMap<ObjectId, ObjectId>,
    constructors: BTreeSet<ObjectId>,
    heap: BTreeMap<ObjectId, HeapCompanions>,
    execution: BTreeSet<ObjectId>,
}

impl Image {
    /// Stage exact header facts and owner summaries. Only Proxy or revoker
    /// headers are claimed from other local decoders.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        match key.space {
            Space::Heap if key.key.first() == Some(&1) => return self.observe_header(key, record),
            Space::Heap => self.observe_heap(key, record)?,
            Space::Execution => {
                if let Some(owner) =
                    incompatible_execution(&key.key)?.filter(|owner| self.keys.contains(owner))
                {
                    self.execution.insert(owner);
                }
            }
            Space::Allocation if key.key == OBJECT_ALLOCATION_KEY => {
                if self.frontier.is_some() {
                    return Err(corrupt("duplicate object allocation frontier"));
                }
                self.frontier = Some(u64_record(record)?);
            }
            _ => (),
        }
        Ok(false)
    }

    fn observe_header(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if matches!(
            record.first(),
            Some(&async_from_sync::OBJECT_TAG | &async_generators::HANDLER_TAG)
        ) {
            // Hidden callback headers are never guest Proxy endpoints. Their
            // private decoders own the shape checks.
            return Ok(false);
        }
        let id = ObjectId::read(&key.key[1..])?;
        if self.headers.contains_key(&id) {
            return Err(corrupt(
                "duplicate object header in Proxy relationship view",
            ));
        }
        let header = match objects::decode_point(key, record)? {
            Some(Role::Header {
                brand: Object::Proxy(kind),
                links,
                ..
            }) => {
                let links = match links {
                    Links::LiveProxy { target, handler } => Some((target, handler)),
                    Links::None => None,
                    _ => unreachable!("matched Proxy brand"),
                };
                self.keys.insert(id);
                Header::Proxy { kind, links }
            }
            Some(Role::Header {
                brand: Object::ProxyRevoker,
                links,
                ..
            }) => {
                let proxy = match links {
                    Links::ActiveRevoker(proxy) => {
                        match self.active_revokers.entry(proxy) {
                            Entry::Vacant(slot) => {
                                slot.insert(id);
                            }
                            Entry::Occupied(_) => {
                                return Err(corrupt("multiple active revokers for a Proxy"))
                            }
                        }
                        Some(proxy)
                    }
                    Links::None => None,
                    _ => unreachable!("matched revoker brand"),
                };
                self.keys.insert(id);
                Header::Revoker(proxy)
            }
            Some(Role::Header {
                brand: Object::DerivedScope,
                ..
            }) => return Ok(false),
            Some(Role::Header { brand, .. }) => match brand {
                Object::Function => Header::Function,
                Object::ConstructibleClosure
                | Object::BoundFunction {
                    constructible: true,
                } => Header::Constructor,
                Object::MethodFunction
                | Object::BoundFunction {
                    constructible: false,
                }
                | Object::PromiseFinallyFunction
                | Object::PromiseCombinatorElement => Header::Callable,
                _ => Header::NonCallable,
            },
            None => Header::NonCallable, // Weak owners are valid guest objects.
            _ => unreachable!("matched object header key"),
        };
        self.headers.insert(id, header);
        Ok(matches!(header, Header::Proxy { .. } | Header::Revoker(_)))
    }

    fn observe_heap(&mut self, key: &PointKey, record: &[u8]) -> Result<(), StoreError> {
        let address = key.key.as_slice();
        if let Some(owner) = address
            .strip_prefix(regexp::HEADER_PREFIX)
            .or_else(|| address.strip_prefix(regexp::SOURCE_PREFIX))
        {
            let owner = ObjectId::read(owner)?;
            if self.keys.contains(&owner) {
                self.heap.entry(owner).or_default().incompatible = true;
            }
            return Ok(());
        }
        let Some((&prefix, rest)) = address.split_first() else {
            return Ok(());
        };
        // The binary Heap point families in this tuple put their owner
        // first. Weak keys, tokens, and cell identities follow that owner.
        if !(2..=finalization_cells::TOKEN_INDEX).contains(&prefix) {
            return Ok(());
        }
        let Some((owner, suffix)) = rest.split_at_checked(8) else {
            return Ok(());
        };
        let owner = ObjectId::read(owner)?;
        if prefix == compartment::CONSTRUCTOR
            && suffix.is_empty()
            && matches!(self.headers.get(&owner), Some(Header::Function))
            && compartment::check_constructor_marker(Some(record), || Ok(true))?
            && !self.constructors.insert(owner)
        {
            return Err(corrupt("duplicate compartment constructor marker"));
        }
        if !self.keys.contains(&owner) {
            return Ok(());
        }
        let summary = self.heap.entry(owner).or_default();
        if prefix == PROTOTYPE_PREFIX && suffix.is_empty() {
            let Some(properties::Role::Prototype { target, .. }) =
                properties::decode_point(key, record)?
            else {
                return Err(corrupt(
                    "invalid prototype record in Proxy relationship view",
                ));
            };
            if summary.prototype.is_some() {
                return Err(corrupt("duplicate prototype in Proxy relationship view"));
            }
            summary.prototype = Some(target);
        }
        summary.observe(prefix, suffix, record)
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let lower = after.map_or(Unbounded, Excluded);
        self.keys.range((lower, Unbounded)).next().copied()
    }

    fn require_issued(&self, id: ObjectId) -> Result<(), StoreError> {
        if self
            .frontier
            .is_none_or(|floor| u64::from_be_bytes(id.to_bytes()) > floor)
        {
            return Err(corrupt("unissued Proxy or revoker identity"));
        }
        Ok(())
    }

    fn kind(
        &self,
        identity: Identity,
        authority: &authority::Image,
    ) -> Result<ProxyKind, StoreError> {
        match identity {
            Identity::Object(id) => {
                self.require_issued(id)?;
                match self.headers.get(&id) {
                    Some(Header::Proxy { kind, .. }) => Ok(*kind),
                    Some(Header::Constructor) => Ok(ProxyKind::Constructor),
                    Some(Header::Function) if self.constructors.contains(&id) => {
                        Ok(ProxyKind::Constructor)
                    }
                    Some(Header::Function | Header::Callable | Header::Revoker(_)) => {
                        Ok(ProxyKind::Callable)
                    }
                    Some(Header::NonCallable) => Ok(ProxyKind::NonCallable),
                    None => Err(corrupt("missing or private Proxy guest object endpoint")),
                }
            }
            Identity::Intrinsic(id) => {
                let native = Native::from_manifest_id(id);
                Ok(if is_manifest_constructor(native, PROFILE) {
                    ProxyKind::Constructor
                } else if native.is_callable(PROFILE) {
                    ProxyKind::Callable
                } else {
                    ProxyKind::NonCallable
                })
            }
            Identity::ByteOut {
                authority: id,
                operation,
            } => {
                self.require_issued(id)?;
                authority.require_endowment(id, operation)?;
                Ok(ProxyKind::Callable)
            }
            Identity::WellKnownSymbol(_) | Identity::DynamicSymbol(_) => {
                Err(corrupt("invalid Proxy object endpoint"))
            }
        }
    }

    fn verify_proxy(
        &self,
        owner: ObjectId,
        kind: ProxyKind,
        links: Option<(Identity, Identity)>,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        self.require_issued(owner)?;
        if self.heap.contains_key(&owner) || self.execution.contains(&owner) {
            return Err(corrupt("Proxy has incompatible wrapper companions"));
        }
        let links = links
            .map(|(target, handler)| {
                if self.kind(target, authority)? != kind {
                    return Err(corrupt("Proxy kind disagrees with its target brand"));
                }
                // The handler needs an admitted object role but has no callability
                // requirement. In particular, a revoked Proxy remains an object.
                self.kind(handler, authority)?;
                Ok((target.into(), handler.into()))
            })
            .transpose()?;
        Ok(Joined::Proxy { owner, kind, links })
    }

    pub(crate) fn verify(
        &self,
        owner: Key,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        match self.headers.get(&owner).copied() {
            Some(Header::Proxy { kind, links }) => self.verify_proxy(owner, kind, links, authority),
            Some(Header::Revoker(proxy)) => {
                self.require_issued(owner)?;
                if self.execution.contains(&owner) {
                    return Err(corrupt("revoker has incompatible execution companion"));
                }
                if let Some(heap) = self.heap.get(&owner) {
                    heap.verify_revoker()?;
                    if let Some(prototype) = heap.prototype.flatten() {
                        self.kind(prototype, authority)?;
                    }
                }
                if let Some(proxy) = proxy {
                    let Some(Header::Proxy {
                        kind,
                        links: Some(links),
                    }) = self.headers.get(&proxy).copied()
                    else {
                        return Err(corrupt("active revoker must name a live Proxy"));
                    };
                    self.verify_proxy(proxy, kind, Some(links), authority)?;
                }
                Ok(Joined::Revoker { owner, proxy })
            }
            _ => Err(corrupt("missing Proxy or revoker header")),
        }
    }
}

fn incompatible_execution(key: &[u8]) -> Result<Option<ObjectId>, StoreError> {
    for prefix in [
        CLOSURE_PREFIX,
        ARROW_RECEIVER_PREFIX,
        promise::RESOLVER_PREFIX,
        method_home::METHOD_HOME_PREFIX,
        promise_finally::KEY_PREFIX,
    ] {
        if let Some(owner) = key.strip_prefix(prefix) {
            return ObjectId::read(owner).map(Some);
        }
    }
    if let Some(address) = key.strip_prefix(bound_function::KEY_PREFIX) {
        if let Some((owner, [bound_function::HEADER])) = address.split_at_checked(8) {
            return ObjectId::read(owner).map(Some);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
