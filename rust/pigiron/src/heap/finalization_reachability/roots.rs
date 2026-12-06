//! Local roles for roots, enrollment and executable artifacts.
//!
//! Registration indexes, markers, and grants carry verification data. A later
//! graph pass checks their companions before they can establish reachability.

use crate::{
    program_wire::load_for_profile,
    store::{PointKey, Space, StoreError},
    syntax::{identifier_part, identifier_start},
    vm::Cell,
};

use super::{Identity, RegistrationProfile, PROFILE};
use crate::heap::{
    compartment, corrupt, decode_value_for_profile, promise::MAX_VALUE_BYTES, u32_record,
    u64_record, ObjectId, NAMED_ROOT_PREFIX,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Role {
    NamedRoot {
        name: String,
        value: Option<Identity>,
    },
    GlobalRegistration {
        compartment: u64,
        global: ObjectId,
    },
    GuestRegistration {
        compartment: u64,
        receiver: ObjectId,
    },
    GlobalIdentityMarker {
        global: ObjectId,
    },
    GuestAllocationFrontier {
        last: u64,
    },
    Receiver {
        receiver: ObjectId,
        compartment: u64,
        global: ObjectId,
    },
    ConstructorMarker {
        constructor: ObjectId,
    },
    LexicalBinding {
        compartment: u64,
        name: String,
        mutable: bool,
        initialized: bool,
        value: Option<Identity>,
    },
    // Global var and function values belong to ordinary property records.
    DeclaredGlobalName {
        compartment: u64,
        name: String,
    },
    EndowmentHome {
        authority: ObjectId,
        operation: u32,
        compartment: u64,
    },
    CodeGrant {
        compartment: u64,
        guest: bool,
        source: [u8; 32],
        artifact: [u8; 32],
    },
    CodeArtifact {
        identity: [u8; 32],
        source: [u8; 32],
        functions: usize,
    },
}

fn utf8(bytes: &[u8]) -> Result<String, StoreError> {
    core::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| corrupt("invalid root or binding name"))
}

fn numbered_name(suffix: &[u8]) -> Result<(u64, String), StoreError> {
    let (identity, name) = suffix
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short global declaration key"))?;
    let name =
        core::str::from_utf8(name).map_err(|_| corrupt("invalid global declaration name"))?;
    let mut chars = name.chars();
    if !chars.next().is_some_and(identifier_start) || !chars.all(identifier_part) {
        return Err(corrupt("invalid global declaration name"));
    }
    Ok((u64_record(identity)?, name.to_owned()))
}

fn nonzero_guest(bytes: &[u8]) -> Result<u64, StoreError> {
    let guest = u64_record(bytes)?;
    if guest == 0 {
        return Err(corrupt("zero guest compartment number"));
    }
    Ok(guest)
}

fn digest(bytes: &[u8]) -> Result<[u8; 32], StoreError> {
    bytes
        .try_into()
        .map_err(|_| corrupt("invalid code digest width"))
}

fn marker(record: &[u8]) -> Result<(), StoreError> {
    if record != [1] {
        return Err(corrupt("invalid compartment or declaration marker"));
    }
    Ok(())
}

fn root(key: &[u8], record: &[u8]) -> Result<Option<Role>, StoreError> {
    let role = if let Some(name) = key.strip_prefix(NAMED_ROOT_PREFIX) {
        if record.len() > MAX_VALUE_BYTES {
            return Err(corrupt("named root exceeds Value bounds"));
        }
        Role::NamedRoot {
            name: utf8(name)?,
            value: Identity::from_value(decode_value_for_profile(record, PROFILE)?)?,
        }
    } else if let Some(id) = key.strip_prefix(b"script-global/") {
        Role::GlobalRegistration {
            compartment: u64_record(id)?,
            global: ObjectId::read(record)?,
        }
    } else if let Some(id) = key.strip_prefix(b"script-guest/") {
        Role::GuestRegistration {
            compartment: nonzero_guest(id)?,
            receiver: ObjectId::read(record)?,
        }
    } else if let Some(id) = key.strip_prefix(b"script-global-identity/") {
        marker(record)?;
        Role::GlobalIdentityMarker {
            global: ObjectId::read(id)?,
        }
    } else {
        return Ok(None);
    };
    Ok(Some(role))
}

fn compartment_metadata(key: &[u8], record: &[u8]) -> Result<Option<Role>, StoreError> {
    let role = match key {
        [compartment::RECEIVER, suffix @ ..] => {
            let receiver = ObjectId::read(suffix)?;
            let guest = compartment::GuestCompartment::decode(record)?;
            if receiver == guest.global {
                return Err(corrupt("compartment receiver aliases its global"));
            }
            Role::Receiver {
                receiver,
                compartment: guest.id,
                global: guest.global,
            }
        }
        [compartment::CONSTRUCTOR, suffix @ ..] => {
            marker(record)?;
            Role::ConstructorMarker {
                constructor: ObjectId::read(suffix)?,
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(role))
}

fn execution(key: &[u8], record: &[u8]) -> Result<Option<Role>, StoreError> {
    if let Some(suffix) = key.strip_prefix(b"script-lexical/") {
        let (compartment, name) = numbered_name(suffix)?;
        if record.len() > 1 + MAX_VALUE_BYTES {
            return Err(corrupt("global lexical binding exceeds Value bounds"));
        }
        let cell = Cell::decode(record, PROFILE)?;
        return Ok(Some(Role::LexicalBinding {
            compartment,
            name,
            mutable: record[0] & 1 != 0,
            initialized: cell.value.is_some(),
            value: cell.value.map(Identity::from_value).transpose()?.flatten(),
        }));
    }
    if let Some(suffix) = key.strip_prefix(b"script-function-name/") {
        let (compartment, name) = numbered_name(suffix)?;
        marker(record)?;
        return Ok(Some(Role::DeclaredGlobalName { compartment, name }));
    }
    if let Some(suffix) = key.strip_prefix(b"script-endowment-home/") {
        let (authority, operation) = suffix
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short endowment enrollment key"))?;
        return Ok(Some(Role::EndowmentHome {
            authority: ObjectId::read(authority)?,
            operation: u32_record(operation)?,
            compartment: u64_record(record)?,
        }));
    }
    for (prefix, guest) in [(b"admit:".as_slice(), false), (b"admit-guest:", true)] {
        if let Some(suffix) = key.strip_prefix(prefix) {
            let (compartment, source) = suffix
                .split_at_checked(8)
                .ok_or_else(|| corrupt("short code grant key"))?;
            return Ok(Some(Role::CodeGrant {
                compartment: if guest {
                    nonzero_guest(compartment)?
                } else {
                    u64_record(compartment)?
                },
                guest,
                source: digest(source)?,
                artifact: digest(record)?,
            }));
        }
    }
    Ok(None)
}

fn code(profile: RegistrationProfile, key: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    let identity = digest(key)?;
    let program = load_for_profile(record, profile.script()).map_err(|_| {
        corrupt(match profile {
            RegistrationProfile::Active => "invalid profile-68 artifact",
            RegistrationProfile::Cleanup => "invalid profile-69 artifact",
        })
    })?;
    if program.identity() != Some(identity) {
        return Err(corrupt("code artifact digest disagrees with its key"));
    }
    Ok(Role::CodeArtifact {
        identity,
        source: program
            .source_digest()
            .ok_or_else(|| corrupt("code artifact lacks a source digest"))?,
        functions: program.functions().len(),
    })
}

// FINREACH-COVERAGE-1: decode only this tranche's local roles. Unknown points
// remain unclassified, even when a known family shares their key in another space.
pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    decode_point_for(RegistrationProfile::Active, key, record)
}

pub(super) fn decode_point_for(
    profile: RegistrationProfile,
    key: &PointKey,
    record: &[u8],
) -> Result<Option<Role>, StoreError> {
    match key.space {
        Space::Root => root(&key.key, record),
        Space::Heap => compartment_metadata(&key.key, record),
        Space::Execution => execution(&key.key, record),
        Space::Code => code(profile, &key.key, record).map(Some),
        Space::Allocation if key.key == b"script-compartment" => {
            Ok(Some(Role::GuestAllocationFrontier {
                last: nonzero_guest(record)?,
            }))
        }
        Space::Allocation => Ok(None),
    }
}

#[cfg(test)]
mod tests;
