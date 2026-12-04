//! Indexed checks of weak collection and registration companions.
//!
//! The caller owns this scratch image for one authenticated source. Only that
//! caller can establish source and inventory completeness. The checks here
//! compare fixed-size role metadata, without reading or copying held payloads.

use core::{num::NonZeroU64, ops::Bound};
use std::collections::{btree_map::Entry, BTreeMap};

use super::{references::LocalNode, OwnerKind, PointRole};
use crate::{
    heap::{corrupt, ObjectId},
    store::StoreError,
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
}

#[derive(Clone, Copy)]
struct Payload {
    width: usize,
    value: Option<LocalNode>,
}

#[derive(Clone, Copy)]
struct Registration {
    target: LocalNode,
    token: Option<LocalNode>,
    held_width: usize,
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
    Cell {
        owner: ObjectId,
        registration: Option<Registration>,
        held: Option<Payload>,
        token: Option<LocalNode>,
    },
}

#[derive(Default)]
pub(crate) struct Image {
    groups: BTreeMap<Key, Group>,
}

fn install<T>(slot: &mut Option<T>, value: T, duplicate: &'static str) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt(duplicate));
    }
    *slot = Some(value);
    Ok(())
}

impl Image {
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

    fn insert_cell(
        &mut self,
        owner: ObjectId,
        cell: NonZeroU64,
        role: PointRole,
    ) -> Result<(), StoreError> {
        let Group::Cell {
            owner: observed,
            registration,
            held,
            token,
        } = self.groups.entry(Key::Cell(cell)).or_insert(Group::Cell {
            owner,
            registration: None,
            held: None,
            token: None,
        })
        else {
            unreachable!("cell key only stores a cell group");
        };
        if owner != *observed {
            return Err(corrupt("finalization ordinal has multiple owners"));
        }
        match role {
            PointRole::Registration {
                target,
                token,
                held_width,
                ..
            } => install(
                registration,
                Registration {
                    target: target.into(),
                    token: token.map(Into::into),
                    held_width,
                },
                "duplicate finalization registration",
            ),
            PointRole::Held { width, value, .. } => install(
                held,
                Payload {
                    width,
                    value: value.map(Into::into),
                },
                "duplicate finalization held value",
            ),
            PointRole::TokenIndex { token: key, .. } => {
                install(token, key.into(), "duplicate finalization token marker")
            }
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
            (
                Key::Cell(cell),
                Group::Cell {
                    owner,
                    registration,
                    held,
                    token,
                },
            ) => self.verify_cell(*owner, cell, *registration, *held, *token),
            _ => unreachable!("relationship key fixes its group kind"),
        }
    }

    fn verify_cell(
        &self,
        owner: ObjectId,
        cell: NonZeroU64,
        registration: Option<Registration>,
        held: Option<Payload>,
        token: Option<LocalNode>,
    ) -> Result<Joined, StoreError> {
        self.require_owner(owner, OwnerKind::FinalizationRegistry)?;
        if !matches!(
            self.groups.get(&Key::CellAllocationFloor),
            Some(Group::CellAllocationFloor(floor)) if *floor >= cell
        ) {
            return Err(corrupt("unissued finalization cell ordinal"));
        }
        let (Some(registration), Some(held)) = (registration, held) else {
            return Err(corrupt("missing finalization registration or held value"));
        };
        if registration.held_width != held.width {
            return Err(corrupt(
                "finalization held width disagrees with registration",
            ));
        }
        if registration.token != token {
            return Err(corrupt(
                "finalization token marker disagrees with registration",
            ));
        }
        if Some(registration.target) == held.value {
            return Err(corrupt(
                "finalization target and held value have the same identity",
            ));
        }
        Ok(Joined::Cell {
            owner,
            cell,
            target: registration.target,
            token,
            held: held.value,
        })
    }
}

#[cfg(test)]
mod tests;
