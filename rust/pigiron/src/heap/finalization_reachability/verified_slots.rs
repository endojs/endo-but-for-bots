//! FINREACH-COVERAGE-1: local saved-slot expectations shared by the three
//! suspension formats. The caller checks exact slot coverage and freezes the
//! site, layout, and closure against the same authenticated source.
//!
//! These checks do not validate scope object brands or binding cells, payload
//! identity and operand refinements, or builder and cursor companions.

use std::collections::BTreeSet;

use super::async_frames::{Slot, ValueEncoding};
use crate::{
    compiler::{AwaitSite, Function, LoopKind, Op, PendingSignature, Phase, SpreadKind},
    heap::{
        continuation::{FrameLayout, ReferenceBase, SuspendedPattern, ASYNC_CLOSE_BIT},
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

pub(crate) struct Context {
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
        {
            return Err(corrupt(
                "saved slot extents disagree with verified continuation site",
            ));
        }
        Ok(Self {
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
