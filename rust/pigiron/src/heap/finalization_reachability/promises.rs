//! FINREACH-COVERAGE-1: local Promise scheduler roles at a quiescent input boundary.

use pigiron_promise_codec::{self as codec, ResolverGateId};
use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, Completion, ContinuationId, PromiseId, PromiseState,
    Reaction, ReactionAction, ReactionBranch, ResolverGate, ScriptId, ValueId,
};

use super::{Identity, PROFILE};
use crate::{
    heap::{
        async_from_sync, corrupt, decode_value_for_profile,
        promise::{
            nonzero_word, require_nonzero, CapabilityFields, ResolverSlots, ScriptAssociation,
            CAPABILITY_PREFIX, MAX_PROMISE_REACTIONS, MAX_VALUE_BYTES, RESOLVER_PREFIX,
            SCRIPT_PREFIX, VALUE_PREFIX,
        },
        u64_record, ObjectId, Value,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Links {
    Intrinsic {
        promise: PromiseId,
        resolve: ObjectId,
        reject: ObjectId,
    },
    Generic {
        result: ValueId,
        resolve: CallableId,
        reject: CallableId,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Handler {
    Stored(CallableId),
    Internal(ObjectId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Branch {
    pub(super) home: CompartmentId,
    pub(super) handler: Option<Handler>,
    // Async-generator drain handlers carry their result in an owned companion.
    // A zero wire capability for an internal handler remains provisional until
    // that companion verifies the handler brand and its owner.
    pub(super) result: Option<CapabilityId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PendingReaction {
    Then {
        fulfilled: Branch,
        rejected: Branch,
    },
    Resume {
        home: CompartmentId,
        continuation: ContinuationId,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Callability {
    ObjectHeaderRequired,
    NativeCallable,
    NonCallable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Queue {
        head: u64,
    },
    ScriptAssociation {
        id: ScriptId,
        association: ScriptAssociation,
    },
    State {
        promise: PromiseId,
        state: PromiseState,
    },
    Reaction {
        promise: PromiseId,
        index: u64,
        reaction: PendingReaction,
    },
    Value {
        id: ValueId,
        value: Option<Identity>,
        callable: Callability,
    },
    Resolver {
        owner: ObjectId,
        slots: ResolverSlots,
    },
    Gate {
        id: ResolverGateId,
        state: ResolverGate,
    },
    Capability {
        id: CapabilityId,
        links: Links,
    },
}

fn then_branch(
    branch: ReactionBranch,
    handler: Option<CallableId>,
    result: CapabilityId,
) -> Result<Branch, StoreError> {
    let handler = handler
        .map(|id| {
            require_nonzero(id.0)?;
            if let Some(internal) = async_from_sync::handler_id(PROFILE, id) {
                require_nonzero(u64::from_be_bytes(internal.to_bytes()))?;
                Ok(Handler::Internal(internal))
            } else {
                Ok(Handler::Stored(id))
            }
        })
        .transpose()?;
    let result = if result.0 != 0 {
        Some(result)
    } else if matches!(handler, Some(Handler::Internal(_))) {
        None
    } else {
        return Err(corrupt("missing Promise reaction capability"));
    };
    Ok(Branch {
        home: branch.compartment,
        handler,
        result,
    })
}

fn reaction_role(reaction: Reaction) -> Result<PendingReaction, StoreError> {
    let fulfilled = reaction.on_fulfilled;
    let rejected = reaction.on_rejected;
    match (fulfilled.action, rejected.action) {
        (
            ReactionAction::Then {
                handler: yes,
                result: yes_result,
            },
            ReactionAction::Then {
                handler: no,
                result: no_result,
            },
        ) if yes_result == no_result => Ok(PendingReaction::Then {
            fulfilled: then_branch(fulfilled, yes, yes_result)?,
            rejected: then_branch(rejected, no, no_result)?,
        }),
        (ReactionAction::Resume(continuation), _) if fulfilled == rejected => {
            require_nonzero(continuation.0)?;
            Ok(PendingReaction::Resume {
                home: fulfilled.compartment,
                continuation,
            })
        }
        _ => Err(corrupt(
            "inconsistent branches in persisted Promise reaction",
        )),
    }
}

fn scheduler(key: &[u8], record: &[u8]) -> Result<Role, StoreError> {
    const SELECTOR: usize = b"promise/".len() + 1;
    if key == codec::job_queue_key() {
        let queue =
            codec::decode_job_queue(record).map_err(|_| corrupt("invalid Promise queue"))?;
        if queue.count != 0 {
            return Err(corrupt("runnable Promise queue in quiescent inventory"));
        }
        return Ok(Role::Queue { head: queue.head });
    }
    if key.starts_with(&codec::job_key(0)[..SELECTOR]) {
        return Err(corrupt("runnable Promise job in quiescent inventory"));
    }
    if let Some(suffix) = key.strip_prefix(&codec::promise_state_key(PromiseId(0))[..SELECTOR]) {
        let promise = PromiseId(nonzero_word(suffix)?);
        let state =
            codec::decode_promise_state(record).map_err(|_| corrupt("invalid Promise state"))?;
        match state {
            PromiseState::Pending { count } if count > MAX_PROMISE_REACTIONS => {
                return Err(corrupt("too many pending Promise reactions"));
            }
            PromiseState::Settled(Completion::Fulfill(id) | Completion::Reject(id)) => {
                require_nonzero(id.0)?;
            }
            _ => {}
        }
        return Ok(Role::State { promise, state });
    }
    if let Some(suffix) = key.strip_prefix(&codec::resolver_gate_key(ResolverGateId(0))[..SELECTOR])
    {
        return Ok(Role::Gate {
            id: ResolverGateId(nonzero_word(suffix)?),
            state: codec::decode_resolver_gate(record)
                .map_err(|_| corrupt("invalid Promise resolver gate"))?,
        });
    }
    if let Some(suffix) = key.strip_prefix(&codec::reaction_key(PromiseId(0), 0)[..SELECTOR]) {
        let (promise, index) = suffix
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short Promise reaction key"))?;
        let promise = PromiseId(nonzero_word(promise)?);
        let index = u64_record(index)?;
        if index >= MAX_PROMISE_REACTIONS {
            return Err(corrupt("Promise reaction index outside queue limit"));
        }
        let reaction =
            codec::decode_reaction(record).map_err(|_| corrupt("invalid Promise reaction"))?;
        return Ok(Role::Reaction {
            promise,
            index,
            reaction: reaction_role(reaction)?,
        });
    }
    Err(corrupt("invalid Promise scheduler key"))
}

fn capability(record: &[u8]) -> Result<Links, StoreError> {
    Ok(
        match CapabilityFields::decode(record, PROFILE.has_promise_methods())? {
            CapabilityFields::Intrinsic(pair) => Links::Intrinsic {
                promise: pair.promise,
                resolve: pair.resolve,
                reject: pair.reject,
            },
            CapabilityFields::Generic {
                result,
                resolve,
                reject,
            } => Links::Generic {
                result,
                resolve,
                reject,
            },
        },
    )
}

/// Interpret one record locally. Runtime ownership, typed companion agreement,
/// and graph completeness require verification against the same source.
pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    let key = key.key.as_slice();
    let role = if key.starts_with(b"promise/") {
        scheduler(key, record)?
    } else if let Some(suffix) = key.strip_prefix(SCRIPT_PREFIX) {
        Role::ScriptAssociation {
            id: ScriptId(nonzero_word(suffix)?),
            association: ScriptAssociation::decode(record)?,
        }
    } else if let Some(suffix) = key.strip_prefix(VALUE_PREFIX) {
        let id = ValueId(nonzero_word(suffix)?);
        if record.len() > MAX_VALUE_BYTES {
            return Err(corrupt("Promise value exceeds heap Value bounds"));
        }
        let value = decode_value_for_profile(record, PROFILE)?;
        let callable = match value {
            Value::Object(_) => Callability::ObjectHeaderRequired,
            Value::Native(native) if native.is_callable(PROFILE) => Callability::NativeCallable,
            _ => Callability::NonCallable,
        };
        Role::Value {
            id,
            value: Identity::from_value(value)?,
            callable,
        }
    } else if let Some(suffix) = key.strip_prefix(RESOLVER_PREFIX) {
        Role::Resolver {
            owner: ObjectId::read(suffix)?,
            slots: ResolverSlots::decode(record)?,
        }
    } else if let Some(suffix) = key.strip_prefix(CAPABILITY_PREFIX) {
        Role::Capability {
            id: CapabilityId(nonzero_word(suffix)?),
            links: capability(record)?,
        }
    } else {
        return Ok(None);
    };
    Ok(Some(role))
}

#[cfg(test)]
mod tests;
