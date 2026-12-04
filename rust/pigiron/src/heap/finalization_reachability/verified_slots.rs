//! FINREACH-COVERAGE-1: local saved-slot expectations shared by the three
//! suspension formats. The caller checks exact slot coverage and freezes the
//! site, layout, and closure against the same authenticated source.
//!
//! These checks do not validate scope object brands or binding cells, payload
//! identity and operand refinements, or builder and cursor companions.

use std::collections::BTreeSet;

use super::async_frames::{Slot, ValueEncoding};
use crate::{
    compiler::{
        ActiveClass, AwaitSite, Function, LoopKind, Op, PendingSignature, Phase, SpreadKind,
    },
    heap::{
        classes::ClassBuilderOwner,
        continuation::{
            FrameLayout, ReferenceBase, SuspendedPattern, SuspensionId, ASYNC_CLOSE_BIT,
        },
        corrupt, ObjectId,
    },
    store::StoreError,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Candidate {
    Scope(Option<ObjectId>),
    Value(ValueEncoding),
    Pending(PendingSignature),
    ForOf { offset: u32, adapted: bool },
    ForIn { offset: u32 },
    Pattern { offset: u32, done: bool },
    Reference { offset: u32, base: ReferenceBase },
    Spread { offset: u32, builder: u64 },
    Literal { offset: u32, operand: u32 },
}

impl Candidate {
    pub(super) fn from_slot(slot: &Slot) -> Self {
        match slot {
            Slot::Scope(scope) => Self::Scope(*scope),
            Slot::Value { encoding, .. } => Self::Value(*encoding),
            Slot::Pending(pending) => Self::Pending(pending.signature()),
            Slot::ForOf(iterator) => Self::ForOf {
                offset: iterator.acquire_offset,
                adapted: iterator.adapted,
            },
            Slot::ForIn(slot) => Self::ForIn {
                offset: slot.acquire_offset,
            },
            Slot::Pattern(pattern) => match pattern {
                SuspendedPattern::Open(iterator) => Self::Pattern {
                    offset: iterator.acquire_offset,
                    done: false,
                },
                SuspendedPattern::Done { acquire_offset } => Self::Pattern {
                    offset: *acquire_offset,
                    done: true,
                },
            },
            Slot::Reference(reference) => Self::Reference {
                offset: reference.resolve_offset,
                base: reference.base,
            },
            Slot::Spread(spread) => Self::Spread {
                offset: spread.begin_offset,
                builder: spread.builder,
            },
            Slot::Literal(literal) => Self::Literal {
                offset: literal.begin_offset,
                operand: literal.operand,
            },
        }
    }
}

enum Scope {
    Captured(ObjectId),
    Present,
    Absent,
}

fn local_scope(function: &Function, opener: usize) -> Result<Scope, StoreError> {
    match function.ops.get(opener) {
        Some(Op::EnterScope(bindings) | Op::InstantiateBody(bindings, ..)) => {
            Ok(if bindings.is_empty() {
                Scope::Absent
            } else {
                Scope::Present
            })
        }
        Some(Op::CatchEntry(_) | Op::ClassBegin { .. } | Op::DerivedClassBegin { .. }) => {
            Ok(Scope::Present)
        }
        None if opener == function.ops.len() + 1
            && function
                .formals
                .is_some_and(|layout| layout.contains_expression) =>
        {
            Ok(Scope::Present)
        }
        _ => Err(corrupt("invalid verified local scope opener")),
    }
}

struct Pattern {
    offset: u32,
    may_be_open: bool,
    may_be_done: bool,
}

#[derive(Clone, Copy)]
enum Completion {
    Empty,
    Present,
    Either,
}

/// Expected companion selected by a verified suspension, before joining its
/// persisted builder or heritage record.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct ExpectedClass {
    pub(crate) owner: ClassBuilderOwner,
    pub(crate) artifact: [u8; 32],
    pub(crate) function: u32,
    pub(crate) home: u64,
    pub(crate) global: ObjectId,
    pub(crate) suspension_offset: u32,
    pub(crate) layout: ActiveClass,
    pub(crate) scope: ObjectId,
    /// Frame scopes through the class scope, with absent slots skipped.
    pub(crate) captures: Vec<ObjectId>,
    pub(crate) binding: Option<String>,
}

struct ClassCoordinate {
    layout: ActiveClass,
    scope_end: u32,
    binding: Option<String>,
}

struct ClassContext {
    frame: FrameLayout,
    coordinates: Vec<ClassCoordinate>,
}

pub(crate) struct Context {
    classes: Option<Box<ClassContext>>,
    scopes: Vec<Scope>,
    first_saved: u32,
    saved_count: u32,
    current: Completion,
    required_accumulators: BTreeSet<usize>,
    pending_regions: Vec<usize>,
    for_of: Vec<(u32, bool)>,
    for_in: Vec<u32>,
    patterns: Vec<Pattern>,
    references: Vec<(u32, bool)>,
    spreads: Vec<(u32, SpreadKind)>,
    literals: Vec<(u32, usize)>,
}

impl Context {
    pub(crate) fn new(
        layout: FrameLayout,
        site: &AwaitSite,
        function: &Function,
        captures: &[ObjectId],
    ) -> Result<Self, StoreError> {
        let mut scopes: Vec<_> = captures.iter().copied().map(Scope::Captured).collect();
        scopes.push(Scope::Present);
        for &opener in &site.scope_entries {
            scopes.push(local_scope(function, opener)?);
        }
        let scope_prefix = captures.len() + 1;
        let mut classes = Vec::new();
        for &active in &site.active_classes {
            let scope_end = scope_prefix
                .checked_add(active.scope_depth)
                .filter(|end| active.scope_depth != 0 && *end <= scopes.len())
                .ok_or_else(|| corrupt("invalid suspended class scope extent"))?;
            let binding = match function.ops.get(active.opener) {
                Some(Op::ClassBegin { binding, .. }) if !active.preformation => binding,
                Some(Op::DerivedClassBegin { binding, .. })
                    if !active.preformation || active.next_member == 0 =>
                {
                    binding
                }
                _ => return Err(corrupt("wrong verified suspended class opener or stage")),
            };
            if site.scope_entries.get(active.scope_depth - 1) != Some(&active.opener) {
                return Err(corrupt(
                    "class scope does not correspond to its verified opener",
                ));
            }
            classes.push(ClassCoordinate {
                layout: active,
                scope_end: u32::try_from(scope_end)
                    .map_err(|_| corrupt("suspended class scope exceeds frame width"))?,
                binding: if active.preformation {
                    binding.clone()
                } else {
                    None
                },
            });
        }
        let close = layout.offset & ASYNC_CLOSE_BIT != 0;
        let step = !close && matches!(function.ops.get(site.op_index), Some(Op::ForAwaitStep));
        let current = if close || site.requires_empty_completion {
            Completion::Empty
        } else if step {
            Completion::Present
        } else {
            Completion::Either
        };

        let mut required_accumulators = BTreeSet::new();
        let mut for_of = Vec::new();
        let mut for_in = Vec::new();
        for (index, selected) in site.active_loops.iter().enumerate() {
            let depth = selected.completion_depth;
            if step && index + 1 == site.active_loops.len() {
                if selected.kind != LoopKind::ForAwait || depth != site.saved_completion_count {
                    return Err(corrupt("invalid verified for-await step accumulator"));
                }
            } else {
                if depth >= site.saved_completion_count {
                    return Err(corrupt("verified loop accumulator exceeds frame extent"));
                }
                required_accumulators.insert(depth);
            }
            if selected.kind == LoopKind::ForIn {
                for_in.push(selected.byte_offset);
            } else {
                for_of.push((selected.byte_offset, selected.kind == LoopKind::ForAwait));
            }
        }

        let pending_regions: Vec<_> = site
            .active_regions
            .iter()
            .filter(|region| region.phase == Phase::Finally)
            .map(|region| region.region)
            .collect();
        if scopes.len() != layout.scope_count as usize
            || site.operand_count != layout.operand_count as usize
            || site.saved_completion_count != layout.saved_completion_count as usize
            || Some(pending_regions.len()) != layout.pending_count.map(|count| count as usize)
            || for_of.len() != layout.loop_count as usize
            || for_in.len() != layout.for_in_count as usize
            || site.active_patterns.len() != layout.pattern_count as usize
            || site.binding_references.len() != layout.reference_count as usize
            || site.active_spreads.len() != layout.spread_count as usize
            || site.active_object_literals.len() != layout.literal_count as usize
            || layout.class_count.map(|count| count as usize) != Some(classes.len())
        {
            return Err(corrupt(
                "saved slot extents disagree with verified continuation site",
            ));
        }
        Ok(Self {
            classes: (!classes.is_empty()).then(|| {
                Box::new(ClassContext {
                    frame: layout,
                    coordinates: classes,
                })
            }),
            scopes,
            first_saved: 2 + layout.operand_count,
            saved_count: layout.saved_completion_count,
            current,
            required_accumulators,
            pending_regions,
            for_of,
            for_in,
            patterns: site
                .active_patterns
                .iter()
                .map(|pattern| Pattern {
                    offset: pattern.byte_offset,
                    may_be_open: pattern.may_be_open,
                    may_be_done: pattern.may_be_done,
                })
                .collect(),
            references: site
                .binding_references
                .iter()
                .map(|reference| (reference.byte_offset, reference.explicit_scope.is_some()))
                .collect(),
            spreads: site
                .active_spreads
                .iter()
                .map(|spread| (spread.byte_offset, spread.kind))
                .collect(),
            literals: site
                .active_object_literals
                .iter()
                .map(|literal| (literal.byte_offset, literal.operand))
                .collect(),
        })
    }

    pub(crate) fn class_count(&self) -> u32 {
        self.classes.as_ref().map_or(0, |classes| {
            classes.frame.class_count.expect("verified class count")
        })
    }

    pub(super) fn same_anchor(&self, frame: FrameLayout) -> bool {
        self.classes
            .as_ref()
            .map_or(frame.class_count == Some(0), |classes| {
                let stored = classes.frame;
                stored.artifact == frame.artifact
                    && stored.function == frame.function
                    && stored.offset == frame.offset
                    && stored.callee == frame.callee
                    && stored.home == frame.home
                    && stored.global == frame.global
                    && stored.scope_count == frame.scope_count
                    && stored.class_count == frame.class_count
            })
    }

    pub(super) fn expected_class(
        &self,
        id: SuspensionId,
        slot: u32,
        mut lookup: impl FnMut(u32) -> Option<Candidate>,
    ) -> Result<Option<ExpectedClass>, StoreError> {
        let Some(classes) = &self.classes else {
            return Ok(None);
        };
        let Some(class) = classes.coordinates.get(slot as usize) else {
            return Ok(None);
        };
        let mut scope = None;
        let mut captures = Vec::new();
        let mut seen = BTreeSet::new();
        for index in 0..class.scope_end {
            let Some(Candidate::Scope(value)) = lookup(index) else {
                return Err(corrupt("missing suspended class frame scope"));
            };
            self.verify(index, Candidate::Scope(value))?;
            scope = value;
            if let Some(value) = value {
                if !seen.insert(value) {
                    return Err(corrupt("duplicate suspended class frame scope"));
                }
                captures.push(value);
            }
        }
        let scope = scope.ok_or_else(|| corrupt("missing suspended class lexical scope"))?;
        Ok(Some(ExpectedClass {
            owner: ClassBuilderOwner {
                kind: match id {
                    SuspensionId::Async(_) => 0,
                    SuspensionId::Generator(_) => 1,
                    SuspensionId::AsyncGenerator(_) => 2,
                },
                id: id.word(),
                slot,
            },
            artifact: classes.frame.artifact,
            function: classes.frame.function,
            home: classes.frame.home.0,
            global: classes.frame.global,
            suspension_offset: classes.frame.offset,
            layout: class.layout,
            scope,
            captures,
            binding: class.binding.clone(),
        }))
    }

    pub(crate) fn verify(&self, index: u32, candidate: Candidate) -> Result<(), StoreError> {
        let coordinate = index as usize;
        let matches = match candidate {
            Candidate::Scope(found) => match self.scopes.get(coordinate) {
                Some(Scope::Captured(expected)) => found == Some(*expected),
                Some(Scope::Present) => found.is_some(),
                Some(Scope::Absent) => found.is_none(),
                None => false,
            },
            Candidate::Value(encoding) => self.verify_value(index, encoding),
            Candidate::Pending(signature) => {
                self.pending_regions.get(coordinate) == Some(&signature.region)
            }
            Candidate::ForOf { offset, adapted } => {
                matches!(self.for_of.get(coordinate), Some((expected, asynchronous)) if offset == *expected && (!adapted || *asynchronous))
            }
            Candidate::ForIn { offset } => self.for_in.get(coordinate) == Some(&offset),
            Candidate::Pattern { offset, done } => {
                matches!(self.patterns.get(coordinate), Some(pattern)
                    if pattern.offset == offset
                        && if done { pattern.may_be_done } else { pattern.may_be_open })
            }
            Candidate::Reference { offset, base } => {
                matches!(self.references.get(coordinate), Some((expected, explicit))
                    if offset == *expected && (!explicit || matches!(base, ReferenceBase::Scope(_))))
            }
            Candidate::Spread { offset, .. } => self
                .spreads
                .get(coordinate)
                .is_some_and(|(expected, _)| *expected == offset),
            Candidate::Literal { offset, operand } => {
                self.literals.get(coordinate) == Some(&(offset, operand as usize))
            }
        };
        if !matches {
            return Err(corrupt(
                "saved slot disagrees with verified continuation site",
            ));
        }
        Ok(())
    }

    pub(crate) fn spread_kind(&self, index: u32) -> Result<SpreadKind, StoreError> {
        self.spreads
            .get(index as usize)
            .map(|(_, kind)| *kind)
            .ok_or_else(|| corrupt("spread outside verified Code"))
    }

    fn verify_value(&self, index: u32, encoding: ValueEncoding) -> bool {
        if index == 1 {
            return match self.current {
                Completion::Empty => encoding == ValueEncoding::Empty,
                Completion::Present => encoding == ValueEncoding::PresentOptional,
                Completion::Either => encoding != ValueEncoding::Required,
            };
        }
        if let Some(saved) = index.checked_sub(self.first_saved) {
            return saved < self.saved_count
                && encoding != ValueEncoding::Required
                && (encoding != ValueEncoding::Empty
                    || !self.required_accumulators.contains(&(saved as usize)));
        }
        encoding != ValueEncoding::PresentOptional
    }
}

/// The caller supplies the signatures in index order after verifying exact
/// pending slot coverage. Use the runtime's joint relation for the complete
/// sequence, since legal signatures at separate indices need not coexist.
pub(crate) fn verify_pending(
    site: &AwaitSite,
    signatures: &[PendingSignature],
) -> Result<(), StoreError> {
    if !site.allows_pending(signatures) {
        return Err(corrupt(
            "saved pending completions disagree with verified continuation relation",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
