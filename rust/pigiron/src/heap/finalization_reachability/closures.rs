//! Local roles for callable captures and lexical scopes in format 68.

use std::collections::BTreeSet;

use crate::{
    heap::{
        arrow_new_target::{decode_arrow_new_target, ARROW_NEW_TARGET_PREFIX},
        bound_function::{self, BoundArguments},
        corrupt, decode_value_for_profile,
        derived::{DerivedBinding, DERIVED_ARROW_PREFIX, DERIVED_BINDING_PREFIX},
        method_home::{decode_method_home, METHOD_HOME_PREFIX},
        promise::MAX_VALUE_BYTES,
        u32_record, ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
    syntax::{identifier_part, identifier_start},
    vm::{
        closures::{Closure, ARROW_RECEIVER_PREFIX, CLOSURE_PREFIX},
        Cell,
    },
};

use super::{Identity, PROFILE};

const SCOPE_PREFIX: &[u8] = b"script-scope/";

/// Each companion is owned by the corresponding callable or environment.
/// Endpoint brands, grants, and companion completeness are checked across
/// points by the graph builder.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Role {
    Closure {
        owner: ObjectId,
        artifact: [u8; 32],
        function: u32,
        compartment: u64,
        global: ObjectId,
        /// The outer-to-inner lexical chain captured by the callable.
        scopes: Vec<ObjectId>,
    },
    ScopedBinding {
        scope: ObjectId,
        name: String,
        mutable: bool,
        initialized: bool,
        value: Option<Identity>,
    },
    MethodHome {
        owner: ObjectId,
        home: ObjectId,
    },
    ArrowReceiver {
        owner: ObjectId,
        value: Option<Identity>,
    },
    ArrowNewTarget {
        owner: ObjectId,
        target: Option<Identity>,
    },
    DerivedArrow {
        owner: ObjectId,
        scope: ObjectId,
    },
    DerivedReceiver {
        scope: ObjectId,
        constructor: ObjectId,
        target: Identity,
        receiver: Option<Identity>,
    },
    BoundHeader {
        owner: ObjectId,
        arguments: BoundArguments,
    },
    BoundTarget {
        owner: ObjectId,
        target: Identity,
    },
    BoundReceiver {
        owner: ObjectId,
        value: Option<Identity>,
    },
    BoundArgument {
        owner: ObjectId,
        index: u32,
        width: usize,
        value: Option<Identity>,
    },
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    let key = key.key.as_slice();
    let role = if let Some(address) = key.strip_prefix(CLOSURE_PREFIX) {
        let owner = ObjectId::read(address)?;
        let closure = Closure::decode(record)?;
        let mut distinct = BTreeSet::new();
        if closure.scopes.iter().any(|scope| !distinct.insert(*scope)) {
            return Err(corrupt("duplicate captured closure scope"));
        }
        Role::Closure {
            owner,
            artifact: closure.code,
            function: closure.function,
            compartment: closure.compartment,
            global: closure.global,
            scopes: closure.scopes,
        }
    } else if let Some(address) = key.strip_prefix(SCOPE_PREFIX) {
        decode_scope(address, record)?
    } else if let Some(address) = key.strip_prefix(METHOD_HOME_PREFIX) {
        let owner = ObjectId::read(address)?;
        let home = decode_method_home(record)?;
        if home >= owner {
            return Err(corrupt("invalid method home order"));
        }
        Role::MethodHome { owner, home }
    } else if let Some(address) = key.strip_prefix(ARROW_RECEIVER_PREFIX) {
        check_value_width(record)?;
        Role::ArrowReceiver {
            owner: ObjectId::read(address)?,
            value: Identity::from_value(decode_value_for_profile(record, PROFILE)?)?,
        }
    } else if let Some(address) = key.strip_prefix(ARROW_NEW_TARGET_PREFIX) {
        Role::ArrowNewTarget {
            owner: ObjectId::read(address)?,
            target: Identity::from_value(decode_arrow_new_target(record, PROFILE)?)?,
        }
    } else if let Some(address) = key.strip_prefix(DERIVED_ARROW_PREFIX) {
        let owner = ObjectId::read(address)?;
        let scope = ObjectId::read(record)?;
        if scope >= owner {
            return Err(corrupt("invalid derived arrow scope order"));
        }
        Role::DerivedArrow { owner, scope }
    } else if let Some(address) = key.strip_prefix(DERIVED_BINDING_PREFIX) {
        let scope = ObjectId::read(address)?;
        let binding = DerivedBinding::decode(record, PROFILE)?;
        if binding.constructor >= scope {
            return Err(corrupt("invalid derived receiver scope order"));
        }
        Role::DerivedReceiver {
            scope,
            constructor: binding.constructor,
            target: required_identity(binding.target)?,
            receiver: binding.receiver.map(required_identity).transpose()?,
        }
    } else if let Some(address) = key.strip_prefix(bound_function::KEY_PREFIX) {
        decode_bound(address, record)?
    } else {
        return Ok(None);
    };
    Ok(Some(role))
}

fn decode_scope(address: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    let (owner, name) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short lexical scope binding key"))?;
    let scope = ObjectId::read(owner)?;
    let name = core::str::from_utf8(name).map_err(|_| corrupt("invalid lexical binding name"))?;
    let mut chars = name.chars();
    if !chars.next().is_some_and(identifier_start) || !chars.all(identifier_part) {
        return Err(corrupt("invalid lexical binding name"));
    }
    if record.len() > 1 + MAX_VALUE_BYTES {
        return Err(corrupt("oversized lexical binding record"));
    }
    let cell = Cell::decode(record, PROFILE)?;
    Ok(Role::ScopedBinding {
        scope,
        name: name.to_owned(),
        mutable: record[0] & 1 != 0,
        initialized: cell.value.is_some(),
        value: cell.value.map(Identity::from_value).transpose()?.flatten(),
    })
}

fn decode_bound(address: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    use bound_function::{ARGUMENT, HEADER, RECEIVER, TARGET};

    let (owner, slot) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short bound function capture key"))?;
    let owner = ObjectId::read(owner)?;
    match slot {
        [HEADER] => Ok(Role::BoundHeader {
            owner,
            arguments: BoundArguments::decode(record)?,
        }),
        [TARGET] => {
            let target = bound_capture(record)?;
            let callable = match target {
                Value::Object(id) => id < owner,
                Value::Native(native) => native.is_callable(PROFILE),
                _ => false,
            };
            if !callable {
                return Err(corrupt("invalid bound function target"));
            }
            Ok(Role::BoundTarget {
                owner,
                target: required_identity(target)?,
            })
        }
        [RECEIVER] => Ok(Role::BoundReceiver {
            owner,
            value: Identity::from_value(bound_capture(record)?)?,
        }),
        [ARGUMENT, index @ ..] => {
            let index = u32_record(index)?;
            if index >= bound_function::MAX_BOUND_ARGUMENTS {
                return Err(corrupt("bound argument index exceeds limit"));
            }
            Ok(Role::BoundArgument {
                owner,
                index,
                width: record.len(),
                value: Identity::from_value(bound_capture(record)?)?,
            })
        }
        _ => Err(corrupt("invalid bound function capture slot")),
    }
}

fn bound_capture(record: &[u8]) -> Result<Value, StoreError> {
    check_value_width(record)?;
    bound_function::decode_capture(record, PROFILE)
}

fn check_value_width(record: &[u8]) -> Result<(), StoreError> {
    if record.len() > MAX_VALUE_BYTES {
        return Err(corrupt("oversized callable capture"));
    }
    Ok(())
}

fn required_identity(value: Value) -> Result<Identity, StoreError> {
    Identity::from_value(value)?.ok_or_else(|| corrupt("missing callable capture identity"))
}

#[cfg(test)]
mod tests;
