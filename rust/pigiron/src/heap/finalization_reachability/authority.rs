//! Authority joins over one caller-owned native logical view.
//!
//! Code bodies are authenticated by the local decoder before this image stages
//! their fixed-size metadata. The checker issues no execution authority and
//! makes no claim about inventory completeness.

use core::ops::Bound;
use std::collections::{btree_map::Entry, BTreeMap};

use super::{references::LocalNode, roots, Identity, RegistrationProfile, PROFILE};
use crate::{
    heap::{
        async_from_sync, async_generators, corrupt, decode_admitted_object, u64_record, Native,
        Object, ObjectId, OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    GuestAllocationFrontier,
    DeclarationHome(u64),
    GuestRootObject(ObjectId),
    Global(u64),
    Guest(u64),
    GlobalMarker(ObjectId),
    Receiver(ObjectId),
    Constructor(ObjectId),
    Artifact([u8; 32]),
    Grant {
        home: u64,
        guest: bool,
        source: [u8; 32],
    },
    Endowment {
        authority: ObjectId,
        operation: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    NoEdges,
    Global {
        home: u64,
        global: ObjectId,
    },
    Guest {
        home: u64,
        receiver: ObjectId,
    },
    Grant {
        home: u64,
        guest: bool,
        artifact: [u8; 32],
    },
    Endowment {
        authority: ObjectId,
        operation: u32,
        home: u64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Artifact {
    pub(crate) source: [u8; 32],
    pub(crate) functions: usize,
}

enum Row {
    Marker,
    GuestFrontier(u64),
    Global(ObjectId),
    Guest(ObjectId),
    Receiver { home: u64, global: ObjectId },
    Artifact(Artifact),
    Grant([u8; 32]),
    Endowment(u64),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Brand {
    Ordinary,
    Function,
    Callable,
    DerivedScope,
    Other,
}

#[derive(Default)]
pub(crate) struct Image {
    profile: RegistrationProfile,
    rows: BTreeMap<Key, Row>,
    globals: BTreeMap<ObjectId, u64>,
    brands: BTreeMap<ObjectId, Brand>,
    object_frontier: Option<u64>,
}

fn install<K: Ord, V>(
    index: &mut BTreeMap<K, V>,
    key: K,
    value: V,
    duplicate: &'static str,
) -> Result<(), StoreError> {
    match index.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt(duplicate)),
    }
}

impl Image {
    pub(crate) fn for_profile(profile: RegistrationProfile) -> Self {
        Self {
            profile,
            ..Self::default()
        }
    }

    /// Stage one role for authority verification. True denotes an authority
    /// row or a retained header brand used to verify an authority row.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if key.space == Space::Allocation && key.key == OBJECT_ALLOCATION_KEY {
            let last = u64_record(record)?;
            if self.object_frontier.is_some() {
                return Err(corrupt("duplicate object allocation frontier"));
            }
            self.object_frontier = Some(last);
            return Ok(true);
        }
        if key.space == Space::Heap && key.key.first() == Some(&1) {
            let owner = ObjectId::read(&key.key[1..])?;
            if matches!(
                record.first(),
                Some(&async_from_sync::OBJECT_TAG | &async_generators::HANDLER_TAG)
            ) {
                if record.len() != 1 {
                    return Err(corrupt("invalid private handler header"));
                }
                return Ok(false);
            }
            let brand = match decode_admitted_object(record, PROFILE)? {
                Object::Ordinary => Brand::Ordinary,
                Object::Function => Brand::Function,
                Object::DerivedScope => Brand::DerivedScope,
                Object::Map { .. } => return Err(corrupt("legacy Map in native inventory")),
                object if object.is_callable() => Brand::Callable,
                _ => Brand::Other,
            };
            install(
                &mut self.brands,
                owner,
                brand,
                "duplicate authority object header",
            )?;
            return Ok(true);
        }

        let Some(role) = roots::decode_point_for(self.profile, key, record)? else {
            return Ok(false);
        };
        use roots::Role;
        let (key, row) = match role {
            Role::GuestAllocationFrontier { last } => {
                (Key::GuestAllocationFrontier, Row::GuestFrontier(last))
            }
            Role::GlobalRegistration {
                compartment,
                global,
            } => {
                let key = Key::Global(compartment);
                if self.rows.contains_key(&key) || self.globals.contains_key(&global) {
                    return Err(corrupt("duplicate global registration or identity"));
                }
                self.globals.insert(global, compartment);
                self.rows.insert(key, Row::Global(global));
                return Ok(true);
            }
            Role::GuestRegistration {
                compartment,
                receiver,
            } => (Key::Guest(compartment), Row::Guest(receiver)),
            Role::GlobalIdentityMarker { global } => (Key::GlobalMarker(global), Row::Marker),
            Role::Receiver {
                receiver,
                compartment,
                global,
            } => (
                Key::Receiver(receiver),
                Row::Receiver {
                    home: compartment,
                    global,
                },
            ),
            Role::ConstructorMarker { constructor } => (Key::Constructor(constructor), Row::Marker),
            Role::CodeGrant {
                compartment,
                guest,
                source,
                artifact,
            } => (
                Key::Grant {
                    home: compartment,
                    guest,
                    source,
                },
                Row::Grant(artifact),
            ),
            Role::CodeArtifact {
                identity,
                source,
                functions,
            } => (
                Key::Artifact(identity),
                Row::Artifact(Artifact { source, functions }),
            ),
            Role::EndowmentHome {
                authority,
                operation,
                compartment,
            } => (
                Key::Endowment {
                    authority,
                    operation,
                },
                Row::Endowment(compartment),
            ),
            // The graph stores object names without their source roles. Keep
            // the guest-value obligation even if this same object also has a
            // private activation edge. Several bindings can share a check.
            Role::NamedRoot { value, .. } => {
                return Ok(self.observe_guest_root(value));
            }
            Role::LexicalBinding {
                compartment, value, ..
            } => {
                self.rows
                    .entry(Key::DeclarationHome(compartment))
                    .or_insert(Row::Marker);
                self.observe_guest_root(value);
                return Ok(true);
            }
            Role::DeclaredGlobalName { compartment, .. } => {
                self.rows
                    .entry(Key::DeclarationHome(compartment))
                    .or_insert(Row::Marker);
                return Ok(true);
            }
        };
        install(&mut self.rows, key, row, "duplicate authority record")?;
        Ok(true)
    }

    fn observe_guest_root(&mut self, value: Option<Identity>) -> bool {
        let Some(Identity::Object(id)) = value else {
            return false;
        };
        self.rows
            .entry(Key::GuestRootObject(id))
            .or_insert(Row::Marker);
        true
    }

    /// Strict successor for one bounded verification quantum after staging.
    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.rows
            .range((start, Bound::Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    /// Verify an object-space endpoint, including an internal scope, by header
    /// and allocation frontier. Specialized joins still check exact brands.
    pub(crate) fn require_object(&self, object: ObjectId) -> Result<(), StoreError> {
        if !self.brands.contains_key(&object) {
            return Err(corrupt("missing guest object header"));
        }
        if self
            .object_frontier
            .is_none_or(|last| u64::from_be_bytes(object.to_bytes()) > last)
        {
            return Err(corrupt("guest object outside allocation frontier"));
        }
        Ok(())
    }

    /// Guest values may name public objects, with no access to
    /// activation-only derived scopes or private scheduler handlers.
    pub(crate) fn require_guest_object(&self, object: ObjectId) -> Result<(), StoreError> {
        self.require_object(object)?;
        if self.brands.get(&object) == Some(&Brand::DerivedScope) {
            return Err(corrupt("derived scope cannot be a guest object endpoint"));
        }
        Ok(())
    }

    /// Verify a registry's realm and the callback's runtime callable brand.
    /// Its callable companions are checked separately by their owner joins.
    pub(crate) fn require_registry_callback(
        &self,
        realm: u64,
        callback: LocalNode,
    ) -> Result<(), StoreError> {
        self.require_object(self.require_compartment(realm)?)?;
        let callable = match callback {
            LocalNode::Object(id) => {
                self.require_object(id)?;
                matches!(
                    self.brands.get(&id),
                    Some(Brand::Function | Brand::Callable)
                )
            }
            LocalNode::Intrinsic(name) => PROFILE
                .manifest()
                .intrinsic(name)
                .is_some_and(|id| Native::from_manifest_id(id).is_callable(PROFILE)),
            LocalNode::ByteOut {
                authority,
                operation,
            } => {
                self.require_object(authority)?;
                self.require_endowment(authority, operation)?;
                true
            }
            _ => false,
        };
        if !callable {
            return Err(corrupt("finalization registry callback is not callable"));
        }
        Ok(())
    }

    fn require_brand(&self, owner: ObjectId, brand: Brand) -> Result<(), StoreError> {
        if self.brands.get(&owner) != Some(&brand) {
            return Err(corrupt("missing or wrong authority object brand"));
        }
        Ok(())
    }

    fn require_global(&self, home: u64) -> Result<ObjectId, StoreError> {
        let Some(Row::Global(global)) = self.rows.get(&Key::Global(home)) else {
            return Err(corrupt("missing compartment global registration"));
        };
        self.require_brand(*global, Brand::Ordinary)?;
        if !self.rows.contains_key(&Key::GlobalMarker(*global)) {
            return Err(corrupt("missing compartment global identity marker"));
        }
        if self.rows.contains_key(&Key::Receiver(*global)) {
            return Err(corrupt("compartment global is also a guest receiver"));
        }
        Ok(*global)
    }

    fn check_guest(
        &self,
        home: u64,
        global: ObjectId,
        receiver: ObjectId,
    ) -> Result<(), StoreError> {
        if !matches!(
            self.rows.get(&Key::GuestAllocationFrontier),
            Some(Row::GuestFrontier(last)) if home >= *last
        ) {
            return Err(corrupt("guest compartment outside issued frontier"));
        }
        self.require_brand(receiver, Brand::Ordinary)?;
        if !matches!(
            self.rows.get(&Key::Receiver(receiver)),
            Some(Row::Receiver { home: actual, global: actual_global })
                if home == *actual && global == *actual_global
        ) {
            return Err(corrupt("guest registration disagrees with receiver brand"));
        }
        if self.globals.contains_key(&receiver) {
            return Err(corrupt("guest receiver aliases a compartment global"));
        }
        Ok(())
    }

    /// Verify a registered compartment, including all guest companions when
    /// its guest index is present, and return its unique ordinary global.
    pub(crate) fn require_compartment(&self, home: u64) -> Result<ObjectId, StoreError> {
        let global = self.require_global(home)?;
        if let Some(Row::Guest(receiver)) = self.rows.get(&Key::Guest(home)) {
            self.check_guest(home, global, *receiver)?;
        }
        Ok(global)
    }

    fn artifact(&self, identity: [u8; 32]) -> Result<Artifact, StoreError> {
        match self.rows.get(&Key::Artifact(identity)) {
            Some(Row::Artifact(artifact)) => Ok(*artifact),
            _ => Err(corrupt("grant or executable has no Code artifact")),
        }
    }

    /// Check the exact grant for a persisted executable. A registered guest
    /// always uses its guest grant, even if an older numeric grant exists for
    /// that number. A dormant numeric admission never supplies a saved home.
    pub(crate) fn require_grant(
        &self,
        home: u64,
        artifact: [u8; 32],
    ) -> Result<Artifact, StoreError> {
        self.require_compartment(home)?;
        let meta = self.artifact(artifact)?;
        let guest = self.rows.contains_key(&Key::Guest(home));
        let key = Key::Grant {
            home,
            guest,
            source: meta.source,
        };
        if !matches!(self.rows.get(&key), Some(Row::Grant(identity)) if *identity == artifact) {
            return Err(corrupt("executable has no exact compartment grant"));
        }
        Ok(meta)
    }

    /// Check a ByteOut operation enrollment and return its validated home.
    pub(crate) fn require_endowment(
        &self,
        authority: ObjectId,
        operation: u32,
    ) -> Result<u64, StoreError> {
        let Some(Row::Endowment(home)) = self.rows.get(&Key::Endowment {
            authority,
            operation,
        }) else {
            return Err(corrupt("missing exact endowment operation enrollment"));
        };
        self.require_brand(authority, Brand::Function)?;
        self.require_compartment(*home)?;
        Ok(*home)
    }

    /// Check one observed logical authority key with fixed-count index probes.
    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        let row = self
            .rows
            .get(&key)
            .ok_or_else(|| corrupt("unknown authority key"))?;
        match (key, row) {
            (Key::GuestAllocationFrontier, Row::GuestFrontier(last)) => {
                if !self.rows.contains_key(&Key::Guest(*last)) {
                    return Err(corrupt("guest frontier has no matching registration"));
                }
                self.require_compartment(*last)?;
                Ok(Joined::NoEdges)
            }
            (Key::DeclarationHome(home), Row::Marker) => {
                self.require_compartment(home)?;
                Ok(Joined::NoEdges)
            }
            (Key::GuestRootObject(id), Row::Marker) => {
                self.require_guest_object(id)?;
                Ok(Joined::NoEdges)
            }
            (Key::Global(home), Row::Global(_)) => {
                let global = self.require_compartment(home)?;
                Ok(Joined::Global { home, global })
            }
            (Key::Guest(home), Row::Guest(receiver)) => {
                self.require_compartment(home)?;
                Ok(Joined::Guest {
                    home,
                    receiver: *receiver,
                })
            }
            (Key::GlobalMarker(global), Row::Marker) => {
                let home = *self
                    .globals
                    .get(&global)
                    .ok_or_else(|| corrupt("orphaned global identity marker"))?;
                self.require_compartment(home)?;
                Ok(Joined::NoEdges)
            }
            (Key::Receiver(receiver), Row::Receiver { home, .. }) => {
                if !matches!(self.rows.get(&Key::Guest(*home)), Some(Row::Guest(id)) if *id == receiver)
                {
                    return Err(corrupt("orphaned or inconsistent guest receiver brand"));
                }
                self.require_compartment(*home)?;
                Ok(Joined::NoEdges)
            }
            (Key::Constructor(constructor), Row::Marker) => {
                self.require_brand(constructor, Brand::Function)?;
                Ok(Joined::NoEdges)
            }
            (Key::Artifact(_), Row::Artifact(_)) => Ok(Joined::NoEdges),
            (
                Key::Grant {
                    home,
                    guest,
                    source,
                },
                Row::Grant(artifact),
            ) => {
                if self.artifact(*artifact)?.source != source {
                    return Err(corrupt(
                        "compartment grant source disagrees with Code artifact",
                    ));
                }
                if guest {
                    if !self.rows.contains_key(&Key::Guest(home)) {
                        return Err(corrupt("guest grant has no guest compartment"));
                    }
                    self.require_compartment(home)?;
                }
                Ok(Joined::Grant {
                    home,
                    guest,
                    artifact: *artifact,
                })
            }
            (
                Key::Endowment {
                    authority,
                    operation,
                },
                Row::Endowment(_),
            ) => {
                let home = self.require_endowment(authority, operation)?;
                Ok(Joined::Endowment {
                    authority,
                    operation,
                    home,
                })
            }
            _ => unreachable!("authority key fixes its row kind"),
        }
    }
}

#[cfg(test)]
mod tests;
