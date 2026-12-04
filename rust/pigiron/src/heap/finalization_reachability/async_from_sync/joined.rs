//! Local joins over one authenticated, complete point inventory.

use std::{
    collections::{btree_map::Entry, BTreeMap},
    ops::Bound::{Excluded, Unbounded},
};

use pigiron_promise_jobs::{CapabilityId, CompartmentId, PromiseId};

use super::{decode_point, Role};
use crate::{
    heap::{
        async_from_sync::{Capture, Handler, Owner},
        async_generators::HANDLER_TAG,
        corrupt,
        finalization_reachability::{promise_relationships, promises, Identity},
        promise::{nonzero_word, MAX_PROMISE_REACTIONS},
        ObjectId, OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
    vm::closures::{ARROW_RECEIVER_PREFIX, CLOSURE_PREFIX},
};

use promise_relationships::InternalHandler;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Handler(ObjectId),
    Reaction(u64, u64),
    Adapter(u64, u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    NoEdges,
    Handler {
        owner: ObjectId,
        promise: u64,
        index: u64,
        home: u64,
        result: u64,
        done: Option<bool>,
        close_iterator: Option<Identity>,
    },
    NeedsAsyncGeneratorDrain {
        promise: u64,
        index: u64,
        fulfilled: InternalHandler,
        rejected: InternalHandler,
    },
    NeedsAsyncSlot {
        continuation: u64,
        index: u32,
        acquire_offset: u32,
        iterator: Identity,
        next: Option<Identity>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Brand {
    Sync,
    Generator,
}

#[derive(Clone, Copy)]
struct Claim {
    promise: u64,
    index: u64,
    link: InternalHandler,
    fulfilled: bool,
}

#[derive(Default)]
struct Private {
    brand: Option<Brand>,
    capture: Option<Handler>,
    claim: Option<Claim>,
    conflicting_companion: bool,
}

#[derive(Clone, Copy)]
struct Reaction {
    fulfilled: Option<InternalHandler>,
    rejected: Option<InternalHandler>,
}

struct Adapter {
    acquire_offset: u32,
    iterator: Identity,
    next: Option<Identity>,
}

enum Row {
    Handler,
    Reaction(Reaction),
    Adapter(Adapter),
}

struct CapabilityUse {
    source: (u64, u64),
    shared: bool,
}

#[derive(Default)]
pub(crate) struct Image {
    rows: BTreeMap<Key, Row>,
    private: BTreeMap<ObjectId, Private>,
    capabilities: BTreeMap<u64, u64>,
    uses: BTreeMap<u64, CapabilityUse>,
    reactions: BTreeMap<(u64, u64), Reaction>,
    allocation: Option<u64>,
}

fn put_once<T>(target: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if target.is_some() {
        return Err(corrupt("duplicate async-from-sync relationship point"));
    }
    *target = Some(value);
    Ok(())
}

fn insert_once<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V) -> Result<(), StoreError> {
    match map.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt("duplicate async-from-sync relationship point")),
    }
}

impl Image {
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if let Some(role) = decode_point(key, record)? {
            match role {
                Role::HandlerHeader { owner } => {
                    put_once(
                        &mut self.private.entry(owner).or_default().brand,
                        Brand::Sync,
                    )?;
                    self.rows.entry(Key::Handler(owner)).or_insert(Row::Handler);
                }
                Role::HandlerCapture { owner, handler } => {
                    put_once(&mut self.private.entry(owner).or_default().capture, handler)?;
                    self.rows.entry(Key::Handler(owner)).or_insert(Row::Handler);
                }
                Role::AdaptedIterator {
                    continuation,
                    index,
                    acquire_offset,
                    iterator,
                    next,
                } => {
                    insert_once(
                        &mut self.rows,
                        Key::Adapter(continuation, index),
                        Row::Adapter(Adapter {
                            acquire_offset,
                            iterator,
                            next,
                        }),
                    )?;
                }
            }
            return Ok(true);
        }
        if key.space == Space::Allocation && key.key == OBJECT_ALLOCATION_KEY {
            put_once(&mut self.allocation, nonzero_word(record)?)?;
        }
        if key.space == Space::Heap
            && key.key.starts_with(&[1])
            && record.starts_with(&[HANDLER_TAG])
        {
            if record != [HANDLER_TAG] {
                return Err(corrupt("invalid async-generator handler discriminator"));
            }
            let owner = super::private_owner(&key.key[1..])?;
            put_once(
                &mut self.private.entry(owner).or_default().brand,
                Brand::Generator,
            )?;
        }
        if let Some(owner) = conflicting_companion(key)? {
            self.private.entry(owner).or_default().conflicting_companion = true;
        }
        if key.space == Space::Execution
            && (key.key.starts_with(crate::heap::promise::CAPABILITY_PREFIX)
                || key.key.starts_with(b"promise/\x03"))
        {
            match promises::decode_point(key, record)? {
                Some(promises::Role::Capability {
                    id,
                    links: promises::Links::Intrinsic { promise, .. },
                }) => {
                    insert_once(&mut self.capabilities, id.0, promise.0)?;
                }
                Some(promises::Role::Reaction {
                    promise,
                    index,
                    reaction:
                        promises::PendingReaction::Then {
                            fulfilled,
                            rejected,
                        },
                }) => {
                    let source = (promise.0, index);
                    if let Some(result) = fulfilled.result {
                        self.uses
                            .entry(result.0)
                            .and_modify(|use_| use_.shared |= use_.source != source)
                            .or_insert(CapabilityUse {
                                source,
                                shared: false,
                            });
                    }
                    let is_internal = |branch: promises::Branch| {
                        matches!(branch.handler, Some(promises::Handler::Internal(_)))
                    };
                    if is_internal(fulfilled) || is_internal(rejected) {
                        insert_once(
                            &mut self.reactions,
                            source,
                            Reaction {
                                fulfilled: internal_link(fulfilled)?,
                                rejected: internal_link(rejected)?,
                            },
                        )?;
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }

    /// Supply the internal branches from a checked quiescent Promise reaction.
    pub(crate) fn accept_internal_handlers(
        &mut self,
        promise: u64,
        index: u64,
        fulfilled: Option<InternalHandler>,
        rejected: Option<InternalHandler>,
    ) -> Result<(), StoreError> {
        if promise == 0 || index >= MAX_PROMISE_REACTIONS || fulfilled.is_none() {
            return Err(corrupt("missing fulfilled internal Promise handler"));
        }
        if !matches!(
            self.reactions.get(&(promise, index)),
            Some(reaction) if reaction.fulfilled == fulfilled && reaction.rejected == rejected
        ) {
            return Err(corrupt(
                "internal Promise join disagrees with saved reaction branches",
            ));
        }
        if let (Some(yes), Some(no)) = (fulfilled, rejected) {
            if yes.owner == no.owner || yes.home != no.home || yes.result != no.result {
                return Err(corrupt("inconsistent internal Promise branches"));
            }
        }
        let links = [(fulfilled, true), (rejected, false)];
        for (link, _) in links {
            if let Some(link) = link {
                super::private_owner(&link.owner.to_bytes())?;
                if self
                    .private
                    .get(&link.owner)
                    .is_some_and(|private| private.claim.is_some())
                {
                    return Err(corrupt(
                        "private Promise handler has multiple incoming branches",
                    ));
                }
            }
        }
        insert_once(
            &mut self.rows,
            Key::Reaction(promise, index),
            Row::Reaction(Reaction {
                fulfilled,
                rejected,
            }),
        )?;
        for (link, fulfilled) in links {
            if let Some(link) = link {
                self.private.entry(link.owner).or_default().claim = Some(Claim {
                    promise,
                    index,
                    link,
                    fulfilled,
                });
            }
        }
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        match after {
            Some(key) => self.rows.range((Excluded(key), Unbounded)).next(),
            None => self.rows.first_key_value(),
        }
        .map(|(&key, _)| key)
    }

    fn private(&self, owner: ObjectId) -> Result<&Private, StoreError> {
        let id = u64::from_be_bytes(owner.to_bytes());
        let private = self
            .private
            .get(&owner)
            .ok_or_else(|| corrupt("unknown private Promise handler"))?;
        if self.allocation.is_none_or(|allocation| id > allocation) || private.conflicting_companion
        {
            return Err(corrupt(
                "unissued or multiply branded private Promise handler",
            ));
        }
        Ok(private)
    }

    fn sync_capture(
        &self,
        owner: ObjectId,
        promises: &promise_relationships::Image,
    ) -> Result<(&Handler, Claim), StoreError> {
        let private = self.private(owner)?;
        let Some(handler) = private.capture.as_ref() else {
            return Err(corrupt("missing async-from-sync handler capture"));
        };
        let Some(claim) = private.claim else {
            return Err(corrupt("orphan async-from-sync handler capture"));
        };
        let Some(result) = claim.link.result else {
            return Err(corrupt("missing async-from-sync result capability"));
        };
        if private.brand != Some(Brand::Sync)
            || self
                .capabilities
                .get(&result)
                .is_none_or(|target| *target == claim.promise)
            || !matches!(
                self.uses.get(&result),
                Some(use_) if !use_.shared && use_.source == (claim.promise, claim.index)
            )
        {
            return Err(corrupt("invalid async-from-sync brand or result ownership"));
        }
        handler.check_use(
            CompartmentId(claim.link.home),
            CapabilityId(result),
            Owner::Reaction(PromiseId(claim.promise), claim.index),
            claim.fulfilled,
        )?;
        promises.require_open_result(result, claim.link.home)?;
        Ok((handler, claim))
    }

    pub(crate) fn verify(
        &self,
        key: Key,
        promises: &promise_relationships::Image,
    ) -> Result<Joined, StoreError> {
        match (key, self.rows.get(&key)) {
            (Key::Handler(owner), Some(Row::Handler)) => {
                let (handler, claim) = self.sync_capture(owner, promises)?;
                let (done, close_iterator) = match &handler.capture {
                    Capture::Result { done } => (Some(*done), None),
                    Capture::Close { iterator } => (None, Identity::from_value(iterator.clone())?),
                };
                if matches!(
                    self.verify(Key::Reaction(claim.promise, claim.index), promises)?,
                    Joined::NeedsAsyncGeneratorDrain { .. }
                ) {
                    return Err(corrupt(
                        "async-from-sync handler claimed by generator drain",
                    ));
                }
                Ok(Joined::Handler {
                    owner,
                    promise: claim.promise,
                    index: claim.index,
                    home: handler.home.0,
                    result: handler.result.0,
                    done,
                    close_iterator,
                })
            }
            (Key::Reaction(promise, index), Some(Row::Reaction(reaction))) => {
                let yes = reaction
                    .fulfilled
                    .ok_or_else(|| corrupt("missing fulfilled private branch"))?;
                if self.private(yes.owner)?.brand == Some(Brand::Generator) {
                    let no = reaction
                        .rejected
                        .ok_or_else(|| corrupt("missing generator drain rejection branch"))?;
                    if yes.result.is_some()
                        || no.result.is_some()
                        || self.private(no.owner)?.brand != Some(Brand::Generator)
                        || self.private(yes.owner)?.capture.is_some()
                        || self.private(no.owner)?.capture.is_some()
                    {
                        return Err(corrupt("mixed private Promise handler brands"));
                    }
                    return Ok(Joined::NeedsAsyncGeneratorDrain {
                        promise,
                        index,
                        fulfilled: yes,
                        rejected: no,
                    });
                }
                let (handler, _) = self.sync_capture(yes.owner, promises)?;
                if let Some(no) = reaction.rejected {
                    self.sync_capture(no.owner, promises)?;
                    if matches!(handler.capture, Capture::Result { done: true }) {
                        return Err(corrupt("completed adaptor result retains iterator close"));
                    }
                }
                Ok(Joined::NoEdges)
            }
            (Key::Adapter(continuation, index), Some(Row::Adapter(adapter))) => {
                Ok(Joined::NeedsAsyncSlot {
                    continuation,
                    index,
                    acquire_offset: adapter.acquire_offset,
                    iterator: adapter.iterator,
                    next: adapter.next,
                })
            }
            _ => Err(corrupt("missing async-from-sync relationship point")),
        }
    }
}

fn internal_link(branch: promises::Branch) -> Result<Option<InternalHandler>, StoreError> {
    match branch.handler {
        Some(promises::Handler::Internal(owner)) => Ok(Some(InternalHandler {
            owner,
            home: branch.home.0,
            result: branch.result.map(|result| result.0),
        })),
        None => Ok(None),
        Some(promises::Handler::Stored(_)) => Err(corrupt(
            "mixed stored and private Promise reaction handlers",
        )),
    }
}

fn conflicting_companion(key: &PointKey) -> Result<Option<ObjectId>, StoreError> {
    if key.space != Space::Execution {
        return Ok(None);
    }
    [
        CLOSURE_PREFIX,
        ARROW_RECEIVER_PREFIX,
        crate::heap::method_home::METHOD_HOME_PREFIX,
        crate::heap::promise::RESOLVER_PREFIX,
    ]
    .into_iter()
    .find_map(|prefix| key.key.strip_prefix(prefix))
    .map(ObjectId::read)
    .transpose()
}
