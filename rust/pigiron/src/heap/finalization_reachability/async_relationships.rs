//! FINREACH-COVERAGE-1: ordinary async frame identity and companion structure.
//!
//! Populate from one authenticated source, finish both the inventory and the
//! Promise reaction join, then verify one key at a time. This image keeps
//! relationship metadata only. It does not establish a valid suspension site,
//! grant, or frame references.

use core::ops::Bound;
use std::collections::{btree_map::Entry, BTreeMap};

use super::async_frames::{self, Role, Slot, ValueEncoding};
use super::verified_slots::{self, Candidate, Context, ExpectedClass};
use crate::{
    compiler::{AwaitSite, ScriptProgram},
    heap::{
        continuation::{FrameLayout, ResumeOwner, SuspendedHeader, SuspensionId, ASYNC_CLOSE_BIT},
        corrupt,
        promise::MAX_PROMISE_REACTIONS,
        ObjectId,
    },
    store::{PointKey, StoreError},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum SlotFamily {
    Scope,
    Value,
    Pending,
    ForOf,
    ForIn,
    Pattern,
    Reference,
    Spread,
    Literal,
}

impl SlotFamily {
    const ALL: [Self; 9] = [
        Self::Scope,
        Self::Value,
        Self::Pending,
        Self::ForOf,
        Self::ForIn,
        Self::Pattern,
        Self::Reference,
        Self::Spread,
        Self::Literal,
    ];

    fn extent(self, header: SuspendedHeader) -> u32 {
        match self {
            Self::Scope => header.scope_count,
            Self::Value => 2 + header.operand_count + header.saved_completion_count,
            Self::Pending => header.pending_count.unwrap_or(0),
            Self::ForOf => header.loop_count,
            Self::ForIn => header.for_in_count,
            Self::Pattern => header.pattern_count,
            Self::Reference => header.reference_count,
            Self::Spread => header.spread_count,
            Self::Literal => header.literal_count,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Frame(u64),
    Slot(u64, SlotFamily, u32),
    IteratorClose(u64),
    LiteralOwner(ObjectId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Joined {
    NoEdges,
    /// Code and its grant, callee/home, selected site (including close state),
    /// open result capability and the roles of present slots still need joins.
    /// The structural check alone confers no root or strong edge.
    NeedsSite {
        continuation: u64,
        header: SuspendedHeader,
    },
    /// A verified Promise reaction without an ordinary-frame candidate may
    /// belong to an async generator. Its owner must still be established.
    NeedsAsyncGeneratorOwner {
        promise: u64,
        index: u64,
        home: u64,
        continuation: u64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Resume {
    promise: u64,
    index: u64,
    home: u64,
}

#[derive(Default)]
struct Frame {
    root: bool,
    header: Option<SuspendedHeader>,
    resume: Option<Resume>,
    slots: [u32; 9],
    last_slots: [Option<u32>; 9],
    close: bool,
    literal_owner: bool,
}

#[derive(Clone, Copy)]
pub(super) struct SlotDetail {
    pub(super) candidate: Candidate,
    pub(super) literal: Option<ObjectId>,
}

impl SlotDetail {
    pub(super) fn from_slot(slot: Slot) -> (SlotFamily, Self) {
        let candidate = Candidate::from_slot(&slot);
        let mut literal = None;
        let family = match slot {
            Slot::Scope(_) => SlotFamily::Scope,
            Slot::Value { .. } => SlotFamily::Value,
            Slot::Pending(_) => SlotFamily::Pending,
            Slot::ForOf(_) => SlotFamily::ForOf,
            Slot::ForIn(_) => SlotFamily::ForIn,
            Slot::Pattern(_) => SlotFamily::Pattern,
            Slot::Reference(_) => SlotFamily::Reference,
            Slot::Spread(_) => SlotFamily::Spread,
            Slot::Literal(record) => {
                literal = Some(record.target);
                SlotFamily::Literal
            }
        };
        (family, Self { candidate, literal })
    }
}

// Pending slots are bounded by the profile's maximum protected-region
// depth. Individual signatures do not prove a permitted path through nested
// finally blocks, so check their ordered tuple while the Code is borrowed.
pub(super) fn slot_context(
    layout: FrameLayout,
    site: &AwaitSite,
    program: &ScriptProgram,
    captures: &[ObjectId],
    mut lookup: impl FnMut(u32) -> Option<Candidate>,
) -> Result<Context, StoreError> {
    let function = layout
        .function
        .checked_sub(1)
        .and_then(|index| program.functions().get(index as usize))
        .ok_or_else(|| corrupt("missing saved slot function"))?;
    let context = Context::new(layout, site, function, captures)?;
    let mut pending = Vec::new();
    for index in 0..layout
        .pending_count
        .ok_or_else(|| corrupt("missing pending slot extent"))?
    {
        let Some(Candidate::Pending(signature)) = lookup(index) else {
            return Err(corrupt("missing pending slot selector"));
        };
        pending.push(signature);
    }
    verified_slots::verify_pending(site, &pending)?;
    Ok(context)
}

enum Row {
    Frame(Frame),
    Slot(SlotDetail),
    IteratorClose,
    LiteralOwner { continuation: u64, index: u32 },
}

#[derive(Default)]
pub(crate) struct Image {
    rows: BTreeMap<Key, Row>,
}

impl Image {
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        let Some(role) = async_frames::decode_point(key, record)? else {
            return Ok(false);
        };
        match role {
            Role::Root { continuation } => {
                let frame = self.frame_mut(continuation.0);
                if frame.root {
                    return Err(corrupt("duplicate ordinary async root"));
                }
                frame.root = true;
            }
            Role::Frame {
                continuation,
                header,
            } => {
                let frame = self.frame_mut(continuation.0);
                if frame.header.is_some() {
                    return Err(corrupt("duplicate ordinary async frame header"));
                }
                frame.header = Some(header);
            }
            Role::Slot {
                continuation,
                index,
                slot,
            } => {
                let (family, detail) = SlotDetail::from_slot(slot);
                self.insert_once(
                    Key::Slot(continuation.0, family, index),
                    Row::Slot(detail),
                    "duplicate ordinary async slot",
                )?;
                // The local codec bounds and the unique key bound the count.
                let frame = self.frame_mut(continuation.0);
                frame.slots[family as usize] += 1;
                let last = &mut frame.last_slots[family as usize];
                *last = (*last).max(Some(index));
            }
            Role::IteratorClose { continuation, .. } => {
                self.insert_once(
                    Key::IteratorClose(continuation.0),
                    Row::IteratorClose,
                    "duplicate ordinary async iterator close",
                )?;
                self.frame_mut(continuation.0).close = true;
            }
            Role::LiteralOwner {
                target,
                continuation,
                index,
            } => {
                self.insert_once(
                    Key::LiteralOwner(target),
                    Row::LiteralOwner {
                        continuation: continuation.0,
                        index,
                    },
                    "duplicate ordinary async object-literal owner",
                )?;
                self.frame_mut(continuation.0).literal_owner = true;
            }
        }
        Ok(true)
    }

    /// Supply a Resume attested by the Promise relationship image. A second
    /// attached reaction is corrupt even if its claimed coordinates agree.
    pub(crate) fn accept_resume(
        &mut self,
        promise: u64,
        index: u64,
        home: u64,
        continuation: u64,
    ) -> Result<(), StoreError> {
        if promise == 0 || index >= MAX_PROMISE_REACTIONS || continuation == 0 {
            return Err(corrupt(
                "invalid ordinary async Promise reaction coordinates",
            ));
        }
        let frame = self.frame_mut(continuation);
        if frame.resume.is_some() {
            return Err(corrupt(
                "multiple Promise reactions claim one async continuation",
            ));
        }
        frame.resume = Some(Resume {
            promise,
            index,
            home,
        });
        Ok(())
    }

    fn frame_mut(&mut self, continuation: u64) -> &mut Frame {
        match self
            .rows
            .entry(Key::Frame(continuation))
            .or_insert_with(|| Row::Frame(Frame::default()))
        {
            Row::Frame(frame) => frame,
            _ => unreachable!("async frame row has its own key family"),
        }
    }

    fn insert_once(&mut self, key: Key, row: Row, error: &'static str) -> Result<(), StoreError> {
        match self.rows.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert(row);
                Ok(())
            }
            Entry::Occupied(_) => Err(corrupt(error)),
        }
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        match after {
            Some(after) => self
                .rows
                .range((Bound::Excluded(after), Bound::Unbounded))
                .next(),
            None => self.rows.first_key_value(),
        }
        .map(|(&key, _)| key)
    }

    fn header(&self, continuation: u64) -> Result<SuspendedHeader, StoreError> {
        let Some(Row::Frame(Frame {
            header: Some(header),
            root: true,
            ..
        })) = self.rows.get(&Key::Frame(continuation))
        else {
            return Err(corrupt(
                "async companion has no matching root and frame header",
            ));
        };
        Ok(*header)
    }

    fn verify_frame(continuation: u64, frame: &Frame) -> Result<Joined, StoreError> {
        let resume = frame
            .resume
            .ok_or_else(|| corrupt("async frame has no verified Promise reaction"))?;
        let Some(header) = frame.header else {
            if !frame.root && !frame.close && !frame.literal_owner && frame.slots == [0; 9] {
                return Ok(Joined::NeedsAsyncGeneratorOwner {
                    promise: resume.promise,
                    index: resume.index,
                    home: resume.home,
                    continuation,
                });
            }
            return Err(corrupt("ordinary async records lack a frame header"));
        };
        if !frame.root
            || header.awaited.0 != resume.promise
            || header.home.0 != resume.home
            || header.owner != ResumeOwner::PendingReaction(resume.index)
        {
            return Err(corrupt(
                "ordinary async root and Promise reaction disagree with frame",
            ));
        }
        if frame.close != (header.await_offset & ASYNC_CLOSE_BIT != 0)
            || frame.literal_owner != (header.literal_count != 0)
            || SlotFamily::ALL.into_iter().any(|family| {
                let extent = family.extent(header);
                frame.slots[family as usize] != extent
                    || frame.last_slots[family as usize].is_some_and(|last| last >= extent)
            })
        {
            return Err(corrupt(
                "ordinary async frame has missing or surplus companions",
            ));
        }
        Ok(Joined::NeedsSite {
            continuation,
            header,
        })
    }

    fn verify_slot(
        &self,
        continuation: u64,
        family: SlotFamily,
        index: u32,
        detail: SlotDetail,
    ) -> Result<(), StoreError> {
        let header = self.header(continuation)?;
        if index >= family.extent(header) {
            return Err(corrupt("async slot outside owning frame extent"));
        }
        match detail.candidate {
            Candidate::Value(encoding) => {
                let optional = index == 1 || index >= 2 + header.operand_count;
                if (optional && encoding == ValueEncoding::Required)
                    || (!optional && encoding == ValueEncoding::PresentOptional)
                {
                    return Err(corrupt("async slot framing disagrees with owning frame"));
                }
            }
            Candidate::Literal { .. } => {
                let target = detail
                    .literal
                    .ok_or_else(|| corrupt("missing literal target"))?;
                if !matches!(
                    self.rows.get(&Key::LiteralOwner(target)),
                    Some(Row::LiteralOwner { continuation: owner, index: slot })
                        if *owner == continuation && *slot == index
                ) {
                    return Err(corrupt(
                        "async object-literal slot lacks matching reverse owner",
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn context(
        &self,
        continuation: u64,
        site: &AwaitSite,
        program: &ScriptProgram,
        captures: &[ObjectId],
    ) -> Result<Context, StoreError> {
        let layout = self.header(continuation)?.into();
        slot_context(layout, site, program, captures, |index| {
            self.candidate(continuation, SlotFamily::Pending, index)
        })
    }

    pub(crate) fn expected_class(
        &self,
        continuation: u64,
        checked: &Context,
        slot: u32,
    ) -> Result<Option<ExpectedClass>, StoreError> {
        if !checked.same_anchor(self.header(continuation)?.into()) {
            return Err(corrupt("wrong verified ordinary async class frame"));
        }
        checked.expected_class(
            SuspensionId::Async(pigiron_promise_jobs::ContinuationId(continuation)),
            slot,
            |index| self.candidate(continuation, SlotFamily::Scope, index),
        )
    }

    pub(crate) fn candidate(
        &self,
        continuation: u64,
        family: SlotFamily,
        index: u32,
    ) -> Option<Candidate> {
        match self.rows.get(&Key::Slot(continuation, family, index)) {
            Some(Row::Slot(detail)) => Some(detail.candidate),
            _ => None,
        }
    }

    pub(crate) fn verify(&self, key: Key) -> Result<Joined, StoreError> {
        match (key, self.rows.get(&key)) {
            (Key::Frame(continuation), Some(Row::Frame(frame))) => {
                return Self::verify_frame(continuation, frame);
            }
            (Key::Slot(continuation, family, index), Some(Row::Slot(detail))) => {
                self.verify_slot(continuation, family, index, *detail)?;
            }
            (Key::IteratorClose(continuation), Some(Row::IteratorClose)) => {
                if self.header(continuation)?.await_offset & ASYNC_CLOSE_BIT == 0 {
                    return Err(corrupt(
                        "async iterator close belongs to another suspension kind",
                    ));
                }
            }
            (
                Key::LiteralOwner(target),
                Some(Row::LiteralOwner {
                    continuation,
                    index,
                }),
            ) => {
                let family = SlotFamily::Literal;
                let slot = Key::Slot(*continuation, family, *index);
                let Some(Row::Slot(detail)) = self.rows.get(&slot) else {
                    return Err(corrupt("missing async object-literal slot"));
                };
                if detail.literal != Some(target) {
                    return Err(corrupt(
                        "async object-literal reverse owner lacks matching slot",
                    ));
                }
                self.verify_slot(*continuation, family, *index, *detail)?;
            }
            _ => return Err(corrupt("missing async relationship record")),
        }
        Ok(Joined::NoEdges)
    }
}

#[cfg(test)]
mod tests;
