//! Indexed checks of weak collection and registration companions.
//!
//! The caller owns this scratch image for one authenticated source. Only that
//! caller can establish source and inventory completeness. The checks here
//! compare fixed-size role metadata, without reading or copying held payloads.

use core::{num::NonZeroU64, ops::Bound};
use std::collections::{btree_map::Entry, BTreeMap};

use super::{references::LocalNode, weak_identity, OwnerKind, PointRole};
use crate::{
    heap::{corrupt, finalization_cells as cells, ObjectId},
    store::{
        finalization_eligibility::{
            collection_key,
            records::{decode_owner, decode_vat, ClearedFrame},
            Cell, Order,
        },
        PointKey, Space, StoreError,
    },
};

/// An address at which all corresponding observed roles will be checked.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    CellAllocationFloor,
    Owner(ObjectId),
    WeakMap(ObjectId, LocalNode),
    WeakSet(ObjectId, LocalNode),
    /// Registration ordinals are unique across the vat, including companions.
    Cell(NonZeroU64),
}

/// The checked local relationship. Endpoint, issuer, graph and view proofs
/// remain separate, so these facts alone do not authorize marked membership.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    CellAllocationFloor(NonZeroU64),
    Owner {
        owner: ObjectId,
        kind: OwnerKind,
    },
    Registry {
        owner: ObjectId,
        realm: u64,
        callback: LocalNode,
    },
    WeakMap {
        owner: ObjectId,
        key: LocalNode,
        value: Option<LocalNode>,
    },
    WeakSet {
        owner: ObjectId,
        key: LocalNode,
    },
    Cell {
        owner: ObjectId,
        cell: NonZeroU64,
        target: LocalNode,
        token: Option<LocalNode>,
        held: Option<LocalNode>,
    },
    Cleared {
        owner: ObjectId,
        cell: NonZeroU64,
        collection: NonZeroU64,
        token: Option<LocalNode>,
        held: Option<LocalNode>,
    },
}

#[derive(Clone, Copy)]
struct Payload {
    width: usize,
    value: Option<LocalNode>,
}

#[derive(Clone, Copy)]
struct Registration {
    state: RegistrationState,
    token: Option<LocalNode>,
    held_width: usize,
}

#[derive(Clone, Copy)]
enum RegistrationState {
    Active(LocalNode),
    Cleared(NonZeroU64),
}

struct CellGroup {
    owner: ObjectId,
    registration: Option<Registration>,
    held: Option<Payload>,
    token: Option<LocalNode>,
    vat_index: Option<Order>,
    owner_index: Option<Order>,
}

enum Group {
    CellAllocationFloor(NonZeroU64),
    Owner {
        header: Option<OwnerKind>,
        registry: Option<(u64, LocalNode)>,
    },
    WeakMap {
        membership: Option<u32>,
        value: Option<Payload>,
    },
    WeakSet,
    Cell(CellGroup),
}

#[derive(Default)]
pub(crate) struct Image {
    groups: BTreeMap<Key, Group>,
    collection: Option<NonZeroU64>,
    eligibility: BTreeMap<Order, Cell>,
}

fn install<T>(slot: &mut Option<T>, value: T, duplicate: &'static str) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt(duplicate));
    }
    *slot = Some(value);
    Ok(())
}

impl Image {
    /// Stage a private successor-only point. The caller still decodes all
    /// shared roles through the active format's existing classifier.
    pub(crate) fn insert_successor(
        &mut self,
        key: &PointKey,
        bytes: &[u8],
    ) -> Result<bool, StoreError> {
        if key.space == Space::Allocation && key == &collection_key() {
            return install(
                &mut self.collection,
                cells::decode_cell_id(bytes)?,
                "duplicate finalization collection ordinal",
            )
            .map(|()| true);
        }
        if key.space != Space::Heap {
            return Ok(false);
        }
        match key.key.first().copied() {
            Some(cells::ACTIVE_CELL) if bytes.first() == Some(&0x02) => {
                let (owner, cell) = cells::decode_cell_key(&key.key, cells::ACTIVE_CELL)?;
                let frame = ClearedFrame::decode(bytes)?;
                let token = frame.token.map(weak_identity).transpose()?.map(Into::into);
                let row = self.cell_group(owner, cell)?;
                install(
                    &mut row.registration,
                    Registration {
                        state: RegistrationState::Cleared(frame.collection),
                        token,
                        held_width: frame.held_width,
                    },
                    "duplicate finalization registration",
                )?;
            }
            Some(0x23) => {
                let cell = decode_vat(key, bytes)?;
                if self.eligibility.contains_key(&cell.order) {
                    return Err(corrupt("duplicate vat eligibility order"));
                }
                let group = self.cell_group(cell.owner.into(), cell.order.ordinal)?;
                install(
                    &mut group.vat_index,
                    cell.order,
                    "duplicate vat eligibility row",
                )?;
                self.eligibility.insert(cell.order, cell);
            }
            Some(0x24) => {
                let cell = decode_owner(key, bytes)?;
                let group = self.cell_group(cell.owner.into(), cell.order.ordinal)?;
                install(
                    &mut group.owner_index,
                    cell.order,
                    "duplicate owner eligibility row",
                )?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn collection(&self) -> Option<NonZeroU64> {
        self.collection
    }

    /// Enumerate the checked vat index after all relationship keys have
    /// passed verification. This is a local index, without history authority.
    pub(crate) fn next_eligible(&self, after: Option<Order>) -> Option<Cell> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.eligibility
            .range((start, Bound::Unbounded))
            .next()
            .map(|(_, &cell)| cell)
    }

    fn insert_single(
        &mut self,
        key: Key,
        group: Group,
        duplicate: &'static str,
    ) -> Result<(), StoreError> {
        match self.groups.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert(group);
                Ok(())
            }
            Entry::Occupied(_) => Err(corrupt(duplicate)),
        }
    }

    /// Stage one role decoded from the owning image. Failed duplicate or
    /// inconsistent inserts leave the already staged records unchanged.
    pub(crate) fn insert(&mut self, role: PointRole) -> Result<Key, StoreError> {
        use PointRole::*;
        match role {
            CellAllocationFloor(floor) => {
                let key = Key::CellAllocationFloor;
                self.insert_single(
                    key,
                    Group::CellAllocationFloor(floor),
                    "duplicate finalization allocation floor",
                )?;
                Ok(key)
            }
            OwnerHeader { owner, .. } | RegistryState { owner, .. } => {
                let key = Key::Owner(owner);
                let Group::Owner { header, registry } =
                    self.groups.entry(key).or_insert(Group::Owner {
                        header: None,
                        registry: None,
                    })
                else {
                    unreachable!("owner key only stores an owner group");
                };
                match role {
                    OwnerHeader { kind, .. } => {
                        install(header, kind, "duplicate weak owner header")?
                    }
                    RegistryState {
                        realm, callback, ..
                    } => install(
                        registry,
                        (realm, callback.into()),
                        "duplicate finalization registry state",
                    )?,
                    _ => unreachable!("matched an owner role"),
                }
                Ok(key)
            }
            WeakMapMembership { owner, key, .. } | WeakMapValue { owner, key, .. } => {
                let key = Key::WeakMap(owner, key.into());
                let Group::WeakMap { membership, value } =
                    self.groups.entry(key).or_insert(Group::WeakMap {
                        membership: None,
                        value: None,
                    })
                else {
                    unreachable!("WeakMap key only stores a WeakMap group");
                };
                match role {
                    WeakMapMembership { value_width, .. } => {
                        install(membership, value_width, "duplicate WeakMap membership")?;
                    }
                    WeakMapValue {
                        width, value: v, ..
                    } => install(
                        value,
                        Payload {
                            width,
                            value: v.map(Into::into),
                        },
                        "duplicate WeakMap value",
                    )?,
                    _ => unreachable!("matched a WeakMap role"),
                }
                Ok(key)
            }
            WeakSetMembership { owner, key } => {
                let key = Key::WeakSet(owner, key.into());
                self.insert_single(key, Group::WeakSet, "duplicate WeakSet membership")?;
                Ok(key)
            }
            Registration { owner, cell, .. }
            | Held { owner, cell, .. }
            | TokenIndex { owner, cell, .. } => {
                self.insert_cell(owner, cell, role)?;
                Ok(Key::Cell(cell))
            }
        }
    }

    fn cell_group(
        &mut self,
        owner: ObjectId,
        cell: NonZeroU64,
    ) -> Result<&mut CellGroup, StoreError> {
        let Group::Cell(group) =
            self.groups
                .entry(Key::Cell(cell))
                .or_insert(Group::Cell(CellGroup {
                    owner,
                    registration: None,
                    held: None,
                    token: None,
                    vat_index: None,
                    owner_index: None,
                }))
        else {
            unreachable!("cell key only stores a cell group");
        };
        if owner != group.owner {
            return Err(corrupt("finalization ordinal has multiple owners"));
        }
        Ok(group)
    }

    fn insert_cell(
        &mut self,
        owner: ObjectId,
        cell: NonZeroU64,
        role: PointRole,
    ) -> Result<(), StoreError> {
        let group = self.cell_group(owner, cell)?;
        match role {
            PointRole::Registration {
                target,
                token,
                held_width,
                ..
            } => install(
                &mut group.registration,
                Registration {
                    state: RegistrationState::Active(target.into()),
                    token: token.map(Into::into),
                    held_width,
                },
                "duplicate finalization registration",
            ),
            PointRole::Held { width, value, .. } => install(
                &mut group.held,
                Payload {
                    width,
                    value: value.map(Into::into),
                },
                "duplicate finalization held value",
            ),
            PointRole::TokenIndex { token: key, .. } => install(
                &mut group.token,
                key.into(),
                "duplicate finalization token marker",
            ),
            _ => unreachable!("matched a cell role"),
        }
    }

    /// Next observed relationship key in index order. Enumerate only once the
    /// owning projection has stopped staging facts from its source.
    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.groups
            .range((start, Bound::Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    fn checked_owner(
        &self,
        owner: ObjectId,
    ) -> Result<(OwnerKind, Option<(u64, LocalNode)>), StoreError> {
        let Some(Group::Owner {
            header: Some(kind),
            registry,
        }) = self.groups.get(&Key::Owner(owner))
        else {
            return Err(corrupt("missing weak or finalization owner header"));
        };
        if (*kind == OwnerKind::FinalizationRegistry) != registry.is_some() {
            return Err(corrupt("finalization owner state disagrees with header"));
        }
        Ok((*kind, *registry))
    }

    fn require_owner(&self, owner: ObjectId, expected: OwnerKind) -> Result<(), StoreError> {
        let (kind, _) = self.checked_owner(owner)?;
        if kind != expected {
            return Err(corrupt("incorrect weak or finalization owner brand"));
        }
        Ok(())
    }

    /// Check one known key with a bounded number of fixed-size index probes.
    /// Each group is visited from both directions by enumerating group keys,
    /// including groups created only by a stray companion.
    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        let group = self
            .groups
            .get(&key)
            .ok_or_else(|| corrupt("unknown weak or finalization relationship key"))?;
        match (key, group) {
            (Key::CellAllocationFloor, Group::CellAllocationFloor(floor)) => {
                Ok(Joined::CellAllocationFloor(*floor))
            }
            (Key::Owner(owner), Group::Owner { .. }) => {
                let (kind, registry) = self.checked_owner(owner)?;
                Ok(match registry {
                    Some((realm, callback)) => Joined::Registry {
                        owner,
                        realm,
                        callback,
                    },
                    None => Joined::Owner { owner, kind },
                })
            }
            (Key::WeakMap(owner, key), Group::WeakMap { membership, value }) => {
                self.require_owner(owner, OwnerKind::WeakMap)?;
                let (Some(expected), Some(value)) = (membership, value) else {
                    return Err(corrupt("missing WeakMap membership or value"));
                };
                if u32::try_from(value.width).ok() != Some(*expected) {
                    return Err(corrupt("WeakMap value width disagrees with membership"));
                }
                Ok(Joined::WeakMap {
                    owner,
                    key,
                    value: value.value,
                })
            }
            (Key::WeakSet(owner, key), Group::WeakSet) => {
                self.require_owner(owner, OwnerKind::WeakSet)?;
                Ok(Joined::WeakSet { owner, key })
            }
            (Key::Cell(cell), Group::Cell(group)) => self.verify_cell(cell, group),
            _ => unreachable!("relationship key fixes its group kind"),
        }
    }

    fn verify_cell(&self, cell: NonZeroU64, group: &CellGroup) -> Result<Joined, StoreError> {
        let owner = group.owner;
        self.require_owner(owner, OwnerKind::FinalizationRegistry)?;
        if !matches!(
            self.groups.get(&Key::CellAllocationFloor),
            Some(Group::CellAllocationFloor(floor)) if *floor >= cell
        ) {
            return Err(corrupt("unissued finalization cell ordinal"));
        }
        let (Some(registration), Some(held)) = (group.registration, group.held) else {
            return Err(corrupt("missing finalization registration or held value"));
        };
        if registration.held_width != held.width {
            return Err(corrupt(
                "finalization held width disagrees with registration",
            ));
        }
        if registration.token != group.token {
            return Err(corrupt(
                "finalization token marker disagrees with registration",
            ));
        }
        match registration.state {
            RegistrationState::Active(target) => {
                if group.vat_index.is_some() || group.owner_index.is_some() {
                    return Err(corrupt(
                        "active finalization registration has eligibility rows",
                    ));
                }
                if Some(target) == held.value {
                    return Err(corrupt(
                        "finalization target and held value have the same identity",
                    ));
                }
                Ok(Joined::Cell {
                    owner,
                    cell,
                    target,
                    token: group.token,
                    held: held.value,
                })
            }
            RegistrationState::Cleared(collection) => {
                if self.collection.is_none_or(|last| collection > last) {
                    return Err(corrupt(
                        "cleared finalization collection exceeds issued bound",
                    ));
                }
                let order = Order {
                    clearing_input: collection,
                    ordinal: cell,
                };
                if group.vat_index != Some(order) || group.owner_index != Some(order) {
                    return Err(corrupt("missing or crossed finalization eligibility index"));
                }
                Ok(Joined::Cleared {
                    owner,
                    cell,
                    collection,
                    token: group.token,
                    held: held.value,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests;
