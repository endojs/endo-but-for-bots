//! Local native-68 roles for Promise combinators and async-generator drains.
//!
//! Aggregate slots and handler backlinks carry relationship coordinates. Join
//! them to their owner brand, allocation floor, callback, and Promise or
//! generator records before using their edges. No record here is a root.

use pigiron_promise_jobs::{CompartmentId, PromiseId, ValueId};

use crate::{
    heap::{
        async_from_sync::{Owner, INTERNAL_CALLABLE_BIT},
        async_generators::{self, Handler},
        corrupt,
        promise::nonzero_word,
        promise_aggregate::{self, PromiseCallback, MAX_AGGREGATE_ELEMENTS},
        promise_combinators::{self, Aggregate, Element, Phase, Slot},
        u32_record, ObjectId,
    },
    store::{PointKey, Space, StoreError},
};

const EXECUTOR: &[u8] = b"script-promise-executor/";
const ALL_AGGREGATE: &[u8] = b"script-promise-all/";
const ALL_ELEMENT: &[u8] = b"script-promise-all-element/";
const ALL_SLOT: &[u8] = b"script-promise-all-value/";
const AGGREGATE: &[u8] = b"script-promise-combinator/";
const ELEMENT: &[u8] = b"script-promise-combinator-element/";
const SLOT: &[u8] = b"script-promise-combinator-slot/";
const DRAIN: &[u8] = b"script-async-generator-drain/";
const DRAIN_HANDLER: &[u8] = b"script-async-generator-handler/";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ReactionOwner {
    pub(super) promise: PromiseId,
    pub(super) index: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Executor {
        owner: ObjectId,
        home: CompartmentId,
        resolve: Option<ValueId>,
        reject: Option<ValueId>,
    },
    AllAggregate {
        id: u64,
        home: CompartmentId,
        resolve: ValueId,
        count: u32,
        remaining: u32,
        open: bool,
    },
    AllElement {
        owner: ObjectId,
        home: CompartmentId,
        aggregate: u64,
        index: u32,
    },
    AllSlot {
        aggregate: u64,
        index: u32,
        callback: ObjectId,
        value: Option<ValueId>,
    },
    Aggregate {
        id: u64,
        state: Aggregate,
    },
    Element {
        owner: ObjectId,
        element: Element,
    },
    Slot {
        aggregate: u64,
        index: u32,
        slot: Slot,
    },
    DrainHandlerHeader {
        owner: ObjectId,
    },
    Drain {
        token: u64,
        generator: ObjectId,
        head: u64,
        home: CompartmentId,
        reaction: ReactionOwner,
        fulfilled: ObjectId,
        rejected: ObjectId,
    },
    DrainHandler {
        owner: ObjectId,
        token: u64,
        head: u64,
        home: CompartmentId,
        reaction: ReactionOwner,
        fulfilled: bool,
    },
}

fn slot_address(address: &[u8]) -> Result<(u64, u32), StoreError> {
    let (aggregate, index) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short Promise combinator slot address"))?;
    let aggregate = nonzero_word(aggregate)?;
    let index = u32_record(index)?;
    if index >= MAX_AGGREGATE_ELEMENTS {
        return Err(corrupt("Promise combinator slot index out of bounds"));
    }
    Ok((aggregate, index))
}

fn private_handler(address: &[u8]) -> Result<ObjectId, StoreError> {
    let owner = ObjectId::read(address)?;
    if u64::from_be_bytes(owner.to_bytes()) & INTERNAL_CALLABLE_BIT != 0 {
        return Err(corrupt("invalid private Promise drain handler identity"));
    }
    Ok(owner)
}

fn pending(owner: Owner) -> Result<ReactionOwner, StoreError> {
    let Owner::Reaction(promise, index) = owner else {
        return Err(corrupt("runnable Promise drain in quiescent inventory"));
    };
    Ok(ReactionOwner { promise, index })
}

pub(super) fn decode_point(key: &PointKey, record: &[u8]) -> Result<Option<Role>, StoreError> {
    use Role::*;

    let address = key.key.as_slice();
    if key.space == Space::Heap
        && key.key.first() == Some(&1)
        && record.first() == Some(&async_generators::HANDLER_TAG)
    {
        if record != [async_generators::HANDLER_TAG] {
            return Err(corrupt("invalid Promise drain handler header"));
        }
        return Ok(Some(DrainHandlerHeader {
            owner: private_handler(&address[1..])?,
        }));
    }
    if key.space != Space::Execution {
        return Ok(None);
    }

    let Some((prefix, address)) = [
        EXECUTOR,
        ALL_AGGREGATE,
        ALL_ELEMENT,
        ALL_SLOT,
        AGGREGATE,
        ELEMENT,
        SLOT,
        DRAIN,
        DRAIN_HANDLER,
    ]
    .into_iter()
    .find_map(|prefix| address.strip_prefix(prefix).map(|suffix| (prefix, suffix))) else {
        return Ok(None);
    };
    let role = match prefix {
        EXECUTOR => {
            let owner = ObjectId::read(address)?;
            let Some(PromiseCallback::Executor {
                home,
                resolve,
                reject,
            }) = promise_aggregate::decode_callback(Some(record), None)?
            else {
                return Err(corrupt("invalid Promise capability executor"));
            };
            Executor {
                owner,
                home,
                resolve,
                reject,
            }
        }
        ALL_AGGREGATE => {
            let id = nonzero_word(address)?;
            let state = promise_aggregate::decode_aggregate(record)?;
            AllAggregate {
                id,
                home: state.home,
                resolve: state.resolve,
                count: state.count,
                remaining: state.remaining,
                open: state.open,
            }
        }
        ALL_ELEMENT => {
            let owner = ObjectId::read(address)?;
            let Some(PromiseCallback::Element {
                home,
                aggregate,
                index,
            }) = promise_aggregate::decode_callback(None, Some(record))?
            else {
                return Err(corrupt("invalid Promise.all resolve element"));
            };
            AllElement {
                owner,
                home,
                aggregate,
                index,
            }
        }
        ALL_SLOT => {
            let (aggregate, index) = slot_address(address)?;
            let (callback, value) = promise_aggregate::decode_slot(record)?;
            AllSlot {
                aggregate,
                index,
                callback,
                value,
            }
        }
        AGGREGATE => {
            let id = nonzero_word(address)?;
            let state = promise_combinators::Aggregate::decode(record)?;
            if state.phase == Phase::Enumerating {
                return Err(corrupt(
                    "enumerating Promise combinator in quiescent inventory",
                ));
            }
            Aggregate { id, state }
        }
        ELEMENT => Element {
            owner: ObjectId::read(address)?,
            element: promise_combinators::Element::decode(record)?,
        },
        SLOT => {
            let (aggregate, index) = slot_address(address)?;
            let slot = promise_combinators::Slot::decode(record)?;
            if slot.reject.is_none() && (slot.fulfill.is_some() || slot.filled.is_some())
                || slot.fulfill.is_some_and(|id| slot.reject == Some(id))
            {
                return Err(corrupt("impossible local Promise combinator slot shape"));
            }
            Slot {
                aggregate,
                index,
                slot,
            }
        }
        DRAIN => {
            let token = nonzero_word(address)?;
            let drain = async_generators::Drain::decode(record)?;
            Drain {
                token,
                generator: drain.generator,
                head: drain.head,
                home: drain.home,
                reaction: pending(drain.owner)?,
                fulfilled: private_handler(&drain.fulfilled.to_be_bytes())?,
                rejected: private_handler(&drain.rejected.to_be_bytes())?,
            }
        }
        DRAIN_HANDLER => {
            let owner = private_handler(address)?;
            let handler = Handler::decode(record)?;
            DrainHandler {
                owner,
                token: handler.token,
                head: handler.head,
                home: handler.home,
                reaction: pending(handler.owner)?,
                fulfilled: handler.fulfilled,
            }
        }
        _ => unreachable!("recognized Promise combinator key family"),
    };
    Ok(Some(role))
}

#[cfg(test)]
mod tests;
