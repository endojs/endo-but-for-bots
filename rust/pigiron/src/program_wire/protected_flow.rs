//! Verify protected phase structure and the reachable abstract unwind machine.
mod bindings;
mod dead_private;
mod expressions;
mod logical_members;
mod pattern_states;
mod private_intervals;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use crate::compiler::{
    ActiveClass, ActiveLoop, ActiveObjectLiteral, ActivePattern, ActiveRegion, ActiveSpread,
    Binary as BinaryKind, BindingMode, BindingReference, BindingSuspension, CloseSelector,
    CompletionKind, Destination, FormalLayout, LoopInterval, LoopKind, Op,
    PatternAssignmentReference, PatternOperandKind, PendingRelation, PendingSignature, Phase,
    Region, Suspension, SuspensionMap, TransferKind, Unary as UnaryKind,
};

use super::{flow::operand_effect, WireError};
use expressions::{ExpressionSlot, Role};

const MAX_NESTING: usize = 256;
const MAX_SLOTS: usize = 1024;
pub(super) const MAX_STATES: usize = 1_048_576;

type PhasePath = Option<PhaseId>;
// The phase opener and loop acquire indices determine their relative order.
type UnwindPath = (PhasePath, Option<usize>);

struct CloseCapture {
    path: UnwindPath,
    state: State,
}

#[derive(Clone, Copy)]
pub(super) struct FunctionContext<'a> {
    pub(super) public_class_elements: bool,
    pub(super) private_lexical_scopes: Option<&'a super::private_class_elements::LocalScopes>,
    pub(super) index: usize,
    pub(super) functions: usize,
    pub(super) is_async: bool,
    pub(super) is_generator: bool,
    pub(super) has_templates: bool,
    pub(super) has_patterns: bool,
    pub(super) has_assignment_patterns: bool,
    pub(super) has_spread: bool,
    pub(super) has_object_rest_spread: bool,
    pub(super) has_object_methods: bool,
    pub(super) has_home: bool,
    pub(super) has_base_classes: bool,
    pub(super) has_derived_classes: bool,
    pub(super) derived_receiver: bool,
    pub(super) formals: Option<FormalLayout>,
    pub(super) parameters: &'a [String],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PhaseId {
    region: usize,
    kind: Phase,
}

impl PhaseId {
    fn index(self) -> usize {
        self.region * 3
            + match self.kind {
                Phase::Try => 0,
                Phase::Catch => 1,
                Phase::Finally => 2,
            }
    }
}

struct Structure<'a> {
    regions: &'a [Region],
    destinations: &'a [Destination],
    paths: Vec<PhasePath>,
    parents: Vec<PhasePath>,
    loops: LoopStructure,
    patterns: Vec<Option<usize>>,
    compound_paths: Vec<Option<usize>>,
    compound_sets: BTreeMap<usize, usize>,
    assignment_patterns: bool,
    pattern_reference_paths: Vec<Option<usize>>,
    pattern_extracts: BTreeMap<usize, usize>,
    pattern_writes: BTreeSet<usize>,
    private_paths: Vec<Option<usize>>,
    builder_paths: Vec<Option<usize>>,
    derived_paths: Vec<bool>,
    region_counts: Vec<usize>,
    class_progress: Vec<usize>,
    class_method_owners: BTreeMap<usize, usize>,
    sequential_entries: BTreeSet<usize>,
    super_consumers: BTreeMap<usize, usize>,
    super_spread_finishes: BTreeSet<usize>,
    super_heads: Vec<Option<usize>>,
    logical_members: logical_members::LogicalMembers,
    body: usize,
    generator_start: Option<usize>,
}

impl<'a> Structure<'a> {
    fn compound_path(&self, pc: usize) -> Option<usize> {
        self.compound_paths.get(pc).copied().flatten()
    }

    fn check_compound_intervals(&mut self, ops: &[Op]) -> Result<(), WireError> {
        use Op::*;
        for (pc, op) in ops.iter().enumerate() {
            if let SetNameReference(get) = op {
                let get = *get as usize;
                if get >= pc
                    || !matches!(ops.get(get), Some(GetNameReference(_)))
                    || self.compound_sets.insert(get, pc).is_some()
                {
                    return Err(WireError::ControlFlow);
                }
            }
        }
        if !ops.iter().any(|op| matches!(op, GetNameReference(_))) {
            return Ok(());
        }
        let mut live = Vec::<(usize, usize)>::new();
        self.compound_paths.reserve(ops.len());
        for (pc, op) in ops.iter().enumerate() {
            self.compound_paths.push(live.last().map(|&(get, _)| get));
            match op {
                GetNameReference(_) => {
                    let end = *self.compound_sets.get(&pc).ok_or(WireError::ControlFlow)?;
                    if live.last().is_some_and(|&(_, outer_end)| end >= outer_end) {
                        return Err(WireError::ControlFlow);
                    }
                    if live.len() == MAX_NESTING {
                        return Err(WireError::Bounds);
                    }
                    live.push((pc, end));
                }
                SetNameReference(get) if live.pop() != Some((*get as usize, pc)) => {
                    return Err(WireError::ControlFlow);
                }
                // The reference is scoped to an expression. No instruction on
                // a normal edge may change the environment path below it.
                EnterScope(_) | LeaveScope | InstantiateBody(..) | EnterTry(_) | CatchEntry(_)
                | FinallyEntry(_) | EndPhase(_) | ForOfHeadName(_) | ForOfAcquire(_)
                | ForInAcquire(_) | ForAwaitAcquire(_) | ForOfStep | ForInStep | ForAwaitStep
                | ForOfRepeat | ForInRepeat | ForAwaitRepeat | ReceiveTransfer(..)
                | GeneratorStart | AsyncGeneratorStart | FinishFormals
                    if !live.is_empty() =>
                {
                    return Err(WireError::ControlFlow)
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn check(
        ops: &[Op],
        regions: &'a [Region],
        destinations: &'a [Destination],
        context: FunctionContext<'_>,
    ) -> Result<Self, WireError> {
        use Op::*;
        if regions.len() > ops.len() || destinations.len() > ops.len() {
            return Err(WireError::Bounds);
        }
        let body = super::body_index(ops, context.formals)?;
        if !matches!(ops.get(body), Some(InstantiateBody(..)))
            && (body != 0 || !matches!(ops.first(), Some(EnterScope(_))))
        {
            return Err(WireError::ControlFlow);
        }
        // The inherited InstantiateBody instruction performs the last step
        // of declaration instantiation. No guest body evaluation may run before
        // capture, so the marker must be its immediate successor.
        let async_generator = context.is_async && context.is_generator;
        let generator_start = context.is_generator.then_some(body + 1);
        let generator_marker = if async_generator {
            AsyncGeneratorStart
        } else {
            GeneratorStart
        };
        if generator_start.is_some_and(|start| {
            context.index == 0
                || !matches!(ops.get(body), Some(InstantiateBody(..)))
                || ops.get(start) != Some(&generator_marker)
                || start + 1 >= ops.len()
        }) {
            return Err(WireError::ControlFlow);
        }
        let mut expected = vec![None; ops.len()];
        let mut previous = None;
        for (id, r) in regions.iter().enumerate() {
            if generator_start.is_some_and(|start| r.try_entry <= start)
                || previous.is_some_and(|pc| pc >= r.try_entry)
                || r.end >= ops.len()
                || r.catch_entry.is_none() && r.finally_entry.is_none()
                || r.binding.is_some() && r.catch_entry.is_none()
                || r.patterned_catch
                    && (!context.has_patterns
                        || r.binding.is_some()
                        || !r.catch_entry.is_some_and(|pc| {
                            matches!(ops.get(pc + 1), Some(EnterScope(names))
                            if names.iter().all(|name| name.mutable))
                        }))
                || !ordinary(&ops[r.end])
                || async_generator && matches!(ops[r.end], ReturnFunction)
                || matches!(ops[r.end], SpreadEnd | ObjectLiteralEnd | SuperHeadBegin)
                || (r.end > 0 && matches!(ops[r.end - 1], ObjectLiteralMakeNamed(_)))
            {
                return Err(WireError::ControlFlow);
            }
            let mut entries = [
                (Phase::Try, Some(r.try_entry)),
                (Phase::Catch, r.catch_entry),
                (Phase::Finally, r.finally_entry),
            ]
            .into_iter()
            .filter_map(|(kind, pc)| pc.map(|pc| (kind, pc)))
            .peekable();
            while let Some((kind, pc)) = entries.next() {
                let end = entries.peek().map_or(r.end, |(_, pc)| *pc);
                if end >= ops.len() || pc.checked_add(1).is_none_or(|entry_end| entry_end >= end) {
                    return Err(WireError::ControlFlow);
                }
                let op = match kind {
                    Phase::Try => EnterTry(id as u32),
                    Phase::Catch => CatchEntry(id as u32),
                    Phase::Finally => FinallyEntry(id as u32),
                };
                if ops[pc] != op
                    || ops[end - 1] != EndPhase(id as u32)
                    || expected[pc].replace(PhaseId { region: id, kind }).is_some()
                {
                    return Err(WireError::ControlFlow);
                }
            }
            previous = Some(r.try_entry);
        }

        let mut result = Self {
            regions,
            destinations,
            paths: vec![None; ops.len()],
            parents: vec![None; regions.len()],
            loops: LoopStructure::default(),
            patterns: vec![None; ops.len()],
            compound_paths: Vec::new(),
            compound_sets: BTreeMap::new(),
            assignment_patterns: context.has_assignment_patterns,
            pattern_reference_paths: vec![
                None;
                ops.len() * usize::from(context.has_assignment_patterns)
            ],
            pattern_extracts: BTreeMap::new(),
            pattern_writes: BTreeSet::new(),
            private_paths: vec![None; ops.len()],
            builder_paths: vec![None; ops.len()],
            derived_paths: vec![false; ops.len() * usize::from(context.has_derived_classes)],
            region_counts: vec![0; ops.len() * usize::from(context.has_derived_classes)],
            class_progress: vec![0; ops.len() * usize::from(context.has_base_classes)],
            class_method_owners: BTreeMap::new(),
            sequential_entries: BTreeSet::new(),
            super_consumers: BTreeMap::new(),
            super_spread_finishes: BTreeSet::new(),
            super_heads: vec![None; ops.len()],
            logical_members: logical_members::LogicalMembers::default(),
            body,
            generator_start,
        };
        let mut path: PhasePath = None;
        let mut depth = 0;
        let mut depths = Vec::with_capacity(ops.len());
        for (pc, op) in ops.iter().enumerate() {
            if let Some(phase) = path {
                if regions[phase.region].end == pc {
                    path = result.parents[phase.region];
                    depth -= 1;
                }
            }
            if let Some(entry) = expected[pc] {
                match entry.kind {
                    Phase::Try => {
                        if regions[entry.region].parent != path.map(|p| p.region)
                            || path.is_some_and(|p| regions[entry.region].end > result.phase_end(p))
                        {
                            return Err(WireError::ControlFlow);
                        }
                        result.parents[entry.region] = path;
                        depth += 1;
                        if depth > MAX_NESTING {
                            return Err(WireError::Bounds);
                        }
                    }
                    _ if path.is_some_and(|p| p.region == entry.region) => {}
                    _ => return Err(WireError::ControlFlow),
                }
                path = Some(entry);
            }
            result.paths[pc] = path;
            depths.push(depth);
            match op {
                EnterTry(_) | CatchEntry(_) | FinallyEntry(_) if expected[pc].is_none() => {
                    return Err(WireError::ControlFlow);
                }
                EndPhase(id)
                    if !path.is_some_and(|p| {
                        p.region == *id as usize && result.phase_end(p) == pc + 1
                    }) =>
                {
                    return Err(WireError::ControlFlow);
                }
                ReturnScript if path.is_some() || context.index != 0 => {
                    return Err(WireError::ControlFlow)
                }
                ReturnFunction if context.index == 0 => return Err(WireError::ControlFlow),
                ReturnFunction if async_generator => {
                    if generator_start.is_none_or(|start| pc <= start)
                        || ops.get(pc.wrapping_sub(1)) != Some(&Undefined)
                    {
                        return Err(WireError::ControlFlow);
                    }
                    // Only the defining Undefined can supply this value-free completion.
                    result.sequential_entries.insert(pc);
                }
                Await if !context.is_async || generator_start.is_some_and(|start| pc <= start) => {
                    return Err(WireError::ControlFlow);
                }
                ForAwaitAcquire(_) | ForAwaitStep | ForAwaitRepeat
                    if !context.is_async
                        || pc <= body
                        || generator_start.is_some_and(|start| pc <= start) =>
                {
                    return Err(WireError::ControlFlow);
                }
                GeneratorStart | AsyncGeneratorStart
                    if generator_start != Some(pc) || op != &generator_marker =>
                {
                    return Err(WireError::ControlFlow);
                }
                Yield | YieldDelegate
                    if async_generator || generator_start.is_none_or(|start| pc <= start) =>
                {
                    return Err(WireError::ControlFlow);
                }
                AsyncGeneratorYield | AsyncGeneratorDelegate | AsyncGeneratorReturn
                    if !async_generator || generator_start.is_none_or(|start| pc <= start) =>
                {
                    return Err(WireError::ControlFlow);
                }
                EnterScope(names) if names.len() > MAX_SLOTS => return Err(WireError::Bounds),
                MakeFunction(id) if *id == 0 || *id as usize > context.functions => {
                    return Err(WireError::Format)
                }
                Call(_) | Construct(_) | SuperCall(_) if operand_effect(op)?.0 > MAX_SLOTS => {
                    return Err(WireError::Bounds)
                }
                _ => {}
            }
        }

        let mut previous = None;
        for (id, d) in destinations.iter().enumerate() {
            if generator_start.is_some_and(|start| d.offset <= start)
                || previous.is_some_and(|pc| pc >= d.offset)
                || !matches!(ops.get(d.offset), Some(ReceiveTransfer(i, _)) if *i as usize == id)
                || d.accumulator.is_some_and(|i| i >= d.completions)
                || !match ops.get(d.scope) {
                    Some(EnterScope(_) | InstantiateBody(..)) => true,
                    Some(CatchEntry(id)) => regions[*id as usize].binding.is_some(),
                    _ => false,
                }
            {
                return Err(WireError::ControlFlow);
            }
            if d.operands > MAX_SLOTS || d.completions > MAX_SLOTS {
                return Err(WireError::Bounds);
            }
            previous = Some(d.offset);
        }
        result.loops = LoopStructure::check(ops, destinations, &result.paths, &depths, regions)?;
        result.check_patterns(ops, context, &depths)?;
        result.check_compound_intervals(ops)?;
        result.check_private_intervals(ops, context, &depths)?;
        result.check_expression_instructions(ops, context)?;
        result.index_logical_members(ops)?;
        if regions
            .iter()
            .any(|region| result.sequential_entries.contains(&region.end))
        {
            return Err(WireError::ControlFlow);
        }
        if generator_start.is_some_and(|start| {
            result.loops.paths[start].is_some()
                || result.loops.sinks[start].is_some()
                || result.patterns[start].is_some()
                || result.private_paths[start].is_some()
                || result.super_heads[start].is_some()
        }) {
            return Err(WireError::ControlFlow);
        }
        let catch_scopes: BTreeSet<_> = regions
            .iter()
            .filter(|r| r.patterned_catch)
            .filter_map(|r| r.catch_entry.map(|pc| pc + 1))
            .collect();
        for destination in destinations {
            if let Some(accumulator) = destination.accumulator {
                let mut path = result.loops.paths[destination.offset];
                while let Some(id) = path {
                    let exit = result.loops.definitions[&id].exit;
                    let ReceiveTransfer(exit_id, _) = ops[exit] else {
                        unreachable!()
                    };
                    if accumulator == destinations[exit_id as usize].completions {
                        return Err(WireError::ControlFlow);
                    }
                    path = result.loops.paths[id];
                }
            }
        }
        for (pc, op) in ops.iter().enumerate() {
            if let ReceiveTransfer(id, _) = op {
                if destinations
                    .get(*id as usize)
                    .is_none_or(|d| d.offset != pc)
                {
                    return Err(WireError::ControlFlow);
                }
            }
            if let Break(id) | Continue(id) = op {
                let destination = destinations
                    .get(*id as usize)
                    .ok_or(WireError::ControlFlow)?;
                let kind = if matches!(op, Break(_)) {
                    TransferKind::Break
                } else {
                    TransferKind::Continue
                };
                if ops[destination.offset] != ReceiveTransfer(*id, kind)
                    || !result.is_prefix(result.paths[destination.offset], result.paths[pc])
                    || !result.is_private_prefix(
                        result.private_paths[destination.offset],
                        result.private_paths[pc],
                    )
                    || !result.loops.is_prefix(
                        result.loops.paths[destination.offset],
                        result.loops.paths[pc],
                    )
                    || result.loops.sinks[destination.offset].is_some_and(|acquire| {
                        !result
                            .loops
                            .is_prefix(Some(acquire), result.loops.paths[pc])
                    })
                {
                    return Err(WireError::ControlFlow);
                }
            }
            if let Jump(target)
            | JumpIfFalse(target)
            | JumpIfTrue(target)
            | JumpIfNotNullish(target)
            | LogicalMemberBranch { target, .. } = op
            {
                let to = *target as usize;
                if to == 0
                    || expected.get(to).ok_or(WireError::ControlFlow)?.is_some()
                    || result.compound_path(to) != result.compound_path(pc)
                    || result.logical_members.path(to) != result.logical_members.path(pc)
                    || (pc < body) != (to < body)
                    || async_generator && pc < body && to <= pc
                    || to == body
                    || generator_start.is_some_and(|start| (pc > start) != (to > start))
                    || catch_scopes.contains(&to)
                    || to <= pc && result.derived_paths.get(pc) == Some(&true)
                    || result.private_paths[to] != result.private_paths[pc]
                    || result.class_progress.get(to) != result.class_progress.get(pc)
                    || result.sequential_entries.contains(&to)
                    || result.pattern_reference_paths.get(to)
                        != result.pattern_reference_paths.get(pc)
                    || matches!(ops[to], SpreadEnd | ObjectLiteralEnd | SuperHeadBegin)
                    || matches!(ops[to - 1], ObjectLiteralMakeNamed(_))
                    || result.super_heads[to] != result.super_heads[pc]
                    || result.patterns[to] != result.patterns[pc]
                    || result.paths[to] != result.paths[pc]
                    || result.loops.paths[to] != result.loops.paths[pc]
                    || matches!(
                        ops[to],
                        ForOfStep
                            | ForOfRepeat
                            | ForInStep
                            | ForInRepeat
                            | ForAwaitStep
                            | ForAwaitRepeat
                    )
                    || result.loops.is_exit(to)
                {
                    return Err(WireError::ControlFlow);
                }
            }
            if falls_through(op) {
                let next = *result.paths.get(pc + 1).ok_or(WireError::ControlFlow)?;
                if (result.private_paths[pc] != result.private_paths[pc + 1]
                    && !matches!(
                        op,
                        SpreadBegin(..)
                            | SpreadEnd
                            | ObjectLiteralBegin(_)
                            | ObjectLiteralEnd
                            | ClassBegin { .. }
                            | DerivedClassBegin { .. }
                            | SuperCallBegin { .. }
                            | SuperCall(_)
                            | SuperReceiverBegin { .. }
                            | SuperReference(_)
                            | ClassEnd
                    ))
                    || (result.super_heads[pc] != result.super_heads[pc + 1]
                        && !matches!(op, SuperHeadBegin | SuperFinish(3)))
                    || (result.patterns[pc] != result.patterns[pc + 1]
                        && !matches!(op, PatternAcquire(_) | PatternEnd))
                    || result.loops.is_exit(pc + 1)
                    || (result.loops.paths[pc] != result.loops.paths[pc + 1]
                        && !matches!(op, ForOfAcquire(_) | ForInAcquire(_) | ForAwaitAcquire(_)))
                {
                    return Err(WireError::ControlFlow);
                }
                if result.paths[pc] != next
                    && !matches!(ops[pc + 1], EnterTry(id) if result.parents[id as usize] == result.paths[pc])
                {
                    return Err(WireError::ControlFlow);
                }
            }
        }
        Ok(result)
    }

    fn is_private_prefix(&self, prefix: Option<usize>, mut path: Option<usize>) -> bool {
        while path != prefix {
            let Some(begin) = path else { return false };
            path = self.private_paths[begin];
        }
        true
    }

    fn phase_entry(&self, phase: PhaseId) -> usize {
        let r = &self.regions[phase.region];
        match phase.kind {
            Phase::Try => r.try_entry,
            Phase::Catch => r.catch_entry.unwrap(),
            Phase::Finally => r.finally_entry.unwrap(),
        }
    }

    fn phase_end(&self, phase: PhaseId) -> usize {
        let r = &self.regions[phase.region];
        match phase.kind {
            Phase::Try => r.catch_entry.or(r.finally_entry).unwrap_or(r.end),
            Phase::Catch => r.finally_entry.unwrap_or(r.end),
            Phase::Finally => r.end,
        }
    }

    fn is_prefix(&self, prefix: PhasePath, mut path: PhasePath) -> bool {
        while prefix != path {
            let Some(phase) = path else { return false };
            path = self.parents[phase.region];
        }
        true
    }
}

#[derive(Default)]
struct LoopStructure {
    definitions: BTreeMap<usize, LoopInterval>,
    paths: Vec<Option<usize>>,
    sinks: Vec<Option<usize>>,
}

impl LoopStructure {
    fn check(
        ops: &[Op],
        destinations: &[Destination],
        phases: &[PhasePath],
        depths: &[usize],
        regions: &[Region],
    ) -> Result<Self, WireError> {
        use Op::*;
        let mut result = Self {
            paths: vec![None; ops.len()],
            sinks: vec![None; ops.len()],
            ..Self::default()
        };
        let mut step = vec![None; ops.len()];
        let mut repeat = vec![None; ops.len()];
        for (acquire, op) in ops.iter().enumerate() {
            let (exit, kind, expected_step, expected_repeat) = match op {
                ForOfAcquire(exit) => (exit, LoopKind::ForOf, ForOfStep, ForOfRepeat),
                ForInAcquire(exit) => (exit, LoopKind::ForIn, ForInStep, ForInRepeat),
                ForAwaitAcquire(exit) => (exit, LoopKind::ForAwait, ForAwaitStep, ForAwaitRepeat),
                _ => continue,
            };
            let exit = *exit as usize;
            if exit < acquire + 4 || exit >= ops.len() {
                return Err(WireError::ControlFlow);
            }
            let start = acquire + 1;
            let again = exit - 1;
            let continue_entry = exit - 2;
            let (
                ReceiveTransfer(repeat_id, TransferKind::Continue),
                ReceiveTransfer(exit_id, TransferKind::Break),
            ) = (&ops[continue_entry], &ops[exit])
            else {
                return Err(WireError::ControlFlow);
            };
            let cont = destinations
                .get(*repeat_id as usize)
                .filter(|d| d.offset == continue_entry)
                .ok_or(WireError::ControlFlow)?;
            let brk = destinations
                .get(*exit_id as usize)
                .filter(|d| d.offset == exit)
                .ok_or(WireError::ControlFlow)?;
            if ops[start] != expected_step
                || ops[again] != expected_repeat
                || [start, again, continue_entry, exit]
                    .into_iter()
                    .any(|site| phases[site] != phases[acquire])
                || cont.scope != brk.scope
                || cont.operands != brk.operands
                || cont.completions != brk.completions + 1
                || cont.accumulator.is_some()
                || brk.accumulator.is_some()
                || step[start].replace(acquire).is_some()
                || repeat[again].replace(acquire).is_some()
                || result.sinks[continue_entry].replace(acquire).is_some()
                || result.sinks[exit].replace(acquire).is_some()
            {
                return Err(WireError::ControlFlow);
            }
            result.definitions.insert(
                acquire,
                LoopInterval {
                    kind,
                    acquire,
                    byte_offset: 0,
                    step: start,
                    repeat: again,
                    continue_entry,
                    exit,
                },
            );
        }
        // Derive loop nesting from the marker instructions, including dead code.
        // The acquire and exit see only the enclosing loop path.
        let mut stack = Vec::new();
        for (pc, op) in ops.iter().enumerate() {
            if let Some(exit) = result.sinks[pc].filter(|&id| result.definitions[&id].exit == pc) {
                if stack.pop() != Some(exit) {
                    return Err(WireError::ControlFlow);
                }
            }
            if let Some(start) = step[pc] {
                stack.push(start);
            }
            if stack.len() + depths[pc] > MAX_NESTING {
                return Err(WireError::Bounds);
            }
            let parent = stack.last().copied();
            result.paths[pc] = parent;
            if let Some(loop_interval) = result
                .definitions
                .get(&pc)
                .filter(|interval| interval.kind == LoopKind::ForIn)
            {
                let ReceiveTransfer(exit_id, _) = ops[loop_interval.exit] else {
                    unreachable!()
                };
                if destinations[exit_id as usize].completions < stack.len() + depths[pc] {
                    return Err(WireError::ControlFlow);
                }
            }
            match op {
                ForOfStep | ForInStep | ForAwaitStep if step[pc].is_none() => {
                    return Err(WireError::ControlFlow)
                }
                ForOfRepeat | ForInRepeat | ForAwaitRepeat
                    if repeat[pc].is_none() || repeat[pc] != parent =>
                {
                    return Err(WireError::ControlFlow);
                }
                ForOfAcquire(_) | ForInAcquire(_) | ForAwaitAcquire(_)
                    if parent.is_some_and(|id| {
                        result.definitions[&pc].exit >= result.definitions[&id].continue_entry
                    }) =>
                {
                    return Err(WireError::ControlFlow)
                }
                ReturnScript if parent.is_some() => return Err(WireError::ControlFlow),
                _ => {}
            }
        }
        for r in regions {
            let parent = result.paths[r.try_entry];
            if matches!(
                ops[r.end],
                ForOfStep | ForOfRepeat | ForInStep | ForInRepeat | ForAwaitStep | ForAwaitRepeat
            ) || result.is_exit(r.end)
            {
                return Err(WireError::ControlFlow);
            }
            if [r.catch_entry, r.finally_entry, Some(r.end)]
                .into_iter()
                .flatten()
                .any(|pc| result.paths[pc] != parent)
                || parent.is_some_and(|id| r.end > result.definitions[&id].continue_entry)
            {
                return Err(WireError::ControlFlow);
            }
        }
        Ok(result)
    }

    fn is_exit(&self, pc: usize) -> bool {
        self.sinks[pc].is_some_and(|id| self.definitions[&id].exit == pc)
    }

    fn is_prefix(&self, prefix: Option<usize>, mut path: Option<usize>) -> bool {
        while prefix != path {
            let Some(acquire) = path else { return false };
            path = self.paths[acquire];
        }
        true
    }
}

fn ordinary(op: &Op) -> bool {
    !matches!(
        op,
        Op::EnterTry(_) | Op::CatchEntry(_) | Op::FinallyEntry(_) | Op::EndPhase(_)
    )
}

fn falls_through(op: &Op) -> bool {
    !matches!(
        op,
        Op::Jump(_)
            | Op::Throw
            | Op::ReturnScript
            | Op::ReturnFunction
            | Op::AsyncGeneratorReturn
            | Op::Break(_)
            | Op::Continue(_)
            | Op::EndPhase(_)
            | Op::ForOfStep
            | Op::ForOfRepeat
            | Op::ForInStep
            | Op::ForInRepeat
            | Op::ForAwaitStep
            | Op::ForAwaitRepeat
            | Op::SuperFinish(2)
    )
}

fn can_throw(op: &Op, has_async_loop: bool) -> bool {
    use Op::*;
    match op {
        Load(_)
        | ResolveTypeof(_)
        | Store(_)
        | Key
        | Get
        | GetMemberReference
        | GetNameReference(_)
        | SetNameReference(_)
        | SetMemberReference
        | UpdateName(..)
        | UpdateMember(_)
        | InstantiateBody(..)
        | Set
        | Delete
        | Call(_)
        | Construct(_)
        | DeclareGlobalFunction(_)
        | Await
        | Yield
        | YieldDelegate
        | AsyncGeneratorYield
        | AsyncGeneratorDelegate
        | AsyncGeneratorReturn
        | TemplateToString
        | ForOfSetMember
        | PatternAcquire(_)
        | PatternNext(_)
        | PatternArrayRest
        | PatternEnd
        | PatternObject
        | PatternKey
        | PatternGet(..)
        | PatternGetWithReference(..)
        | PatternObjectRest(_)
        | PatternObjectRestWithReference(..)
        | PatternBind
        | SpreadIterate
        | SpreadEnd
        | ObjectLiteralSpread
        | ObjectLiteralKey
        | ClassBegin { .. }
        | DerivedClassHeritage
        | SuperCall(_)
        | SuperReceiverBegin { .. }
        | ClassKey
        | ClassMethod { .. }
        | ClassPrivateMethod { .. }
        | PrivateGet(_)
        | PrivateSet { .. }
        | PrivateIn(_)
        | PrivateUpdate { .. }
        | SuperGet(_)
        | SuperFinish(0 | 2..=8) => true,
        Unary(operator) => {
            matches!(operator, UnaryKind::Plus | UnaryKind::Minus)
                || (has_async_loop && *operator == UnaryKind::BitNot)
        }
        Binary(operator) => !matches!(
            operator,
            BinaryKind::StrictEqual | BinaryKind::StrictNotEqual
        ),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Layout {
    operands: usize,
    completions: usize,
    scope: Option<usize>,
    kinds: usize,
    strings: usize,
    references: usize,
    private: usize,
    expressions: usize,
    super_head: Option<usize>,
    cursor: usize,
    bound_formals: usize,
    rest: bool,
}

impl Layout {
    fn structural(self) -> Self {
        Self { strings: 0, ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PrivateSlot {
    begin: usize,
    floor: usize,
    role: PrivateRole,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PrivateRole {
    Spread,
    Literal,
    Class {
        next_member: usize,
        preformation: bool,
    },
}

/// Intern sparse operand and private reference stack prefixes at control-flow joins.
struct Slots<T> {
    nodes: Vec<(usize, T, usize)>,
    ids: BTreeMap<(usize, T), usize>,
}

impl<T: Copy + Ord> Slots<T> {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            ids: BTreeMap::new(),
        }
    }

    fn depth(&self, id: usize) -> usize {
        id.checked_sub(1).map_or(0, |id| self.nodes[id].2)
    }

    fn push(&mut self, parent: usize, slot: T) -> usize {
        let depth = self.depth(parent) + 1;
        *self.ids.entry((parent, slot)).or_insert_with(|| {
            self.nodes.push((parent, slot, depth));
            self.nodes.len()
        })
    }

    fn pop(&self, id: usize) -> Option<(usize, T)> {
        id.checked_sub(1).map(|id| {
            let (parent, slot, _) = self.nodes[id];
            (parent, slot)
        })
    }

    fn retains(&self, mut id: usize, prefix: usize) -> bool {
        while self.depth(id) > self.depth(prefix) {
            id = self.nodes[id - 1].0;
        }
        id == prefix
    }

    fn materialize(&self, mut id: usize) -> Vec<T> {
        let mut result = Vec::with_capacity(self.depth(id));
        while let Some((parent, slot)) = self.pop(id) {
            result.push(slot);
            id = parent;
        }
        result.reverse();
        result
    }
}

#[derive(Clone, Copy)]
struct Scope {
    parent: Option<usize>,
    depth: usize,
}

#[derive(Default)]
struct Pending {
    nodes: Vec<(usize, PendingSignature)>,
    ids: BTreeMap<(usize, PendingSignature), usize>,
}

impl Pending {
    fn push(&mut self, parent: usize, signature: PendingSignature) -> usize {
        *self.ids.entry((parent, signature)).or_insert_with(|| {
            self.nodes.push((parent, signature));
            self.nodes.len()
        })
    }

    fn pop(&self, tail: usize, region: usize) -> Result<(usize, PendingSignature), WireError> {
        let entry = tail.checked_sub(1).and_then(|id| self.nodes.get(id));
        match entry {
            Some(&(parent, signature)) if signature.region == region => Ok((parent, signature)),
            _ => Err(WireError::ControlFlow),
        }
    }
}

struct State {
    layout: Layout,
    tails: BTreeSet<usize>,
}

struct Flow<'a> {
    structure: Structure<'a>,
    queue: Vec<(usize, Layout, usize)>,
    states: Vec<Option<State>>,
    bases: Vec<Option<Layout>>,
    loop_bases: BTreeMap<usize, Layout>,
    pattern_bases: BTreeMap<usize, Layout>,
    kinds: Slots<(usize, PatternOperandKind)>,
    strings: Slots<usize>,
    references: Slots<BindingReference>,
    private: Slots<PrivateSlot>,
    expressions: Slots<ExpressionSlot>,
    canonical_super_keys: BTreeSet<usize>,
    scopes: Vec<Option<Scope>>,
    pending: Pending,
    close_captures: BTreeMap<CloseSelector, CloseCapture>,
    budget: &'a mut usize,
    max_operands: usize,
    parameter_scope: Option<usize>,
}

impl Flow<'_> {
    fn check_compound_layout(&self, pc: usize, mut references: usize) -> Result<(), WireError> {
        let mut expected = self.structure.compound_path(pc);
        while let Some((parent, reference)) = self.references.pop(references) {
            references = parent;
            if reference.compound {
                if expected != Some(reference.resolve) {
                    return Err(WireError::ControlFlow);
                }
                expected = self.structure.compound_path(reference.resolve);
            }
        }
        if expected.is_some() {
            return Err(WireError::ControlFlow);
        }
        Ok(())
    }

    fn push_compound_reference(
        &mut self,
        layout: &mut Layout,
        resolve: usize,
        byte_offset: u32,
    ) -> Result<(), WireError> {
        if self.references.depth(layout.references) >= MAX_NESTING {
            return Err(WireError::Bounds);
        }
        layout.references = self.references.push(
            layout.references,
            BindingReference {
                compound: true,
                resolve,
                byte_offset,
                explicit_scope: None,
            },
        );
        Ok(())
    }

    fn pop_binding_reference(
        &self,
        layout: &mut Layout,
        get: Option<usize>,
    ) -> Result<BindingReference, WireError> {
        let (parent, reference) = self
            .references
            .pop(layout.references)
            .ok_or(WireError::ControlFlow)?;
        if reference.compound != get.is_some() || get.is_some_and(|get| get != reference.resolve) {
            return Err(WireError::ControlFlow);
        }
        layout.references = parent;
        Ok(reference)
    }

    fn edge(&mut self, pc: usize, layout: Layout, tail: usize) -> Result<(), WireError> {
        if !self.structure.compound_paths.is_empty() {
            self.check_compound_layout(pc, layout.references)?;
        }
        self.check_extended_reference_depth(pc, layout.expressions)?;
        self.check_logical_layout(pc, layout, None)?;
        let slot = self.states.get_mut(pc).ok_or(WireError::ControlFlow)?;
        if self.private.pop(layout.private).map(|(_, slot)| slot.begin)
            != self.structure.builder_paths[pc]
            || layout.super_head != self.structure.super_heads[pc]
        {
            return Err(WireError::ControlFlow);
        }
        if layout.operands > MAX_SLOTS || layout.completions > MAX_SLOTS {
            return Err(WireError::Bounds);
        }
        let state = slot.get_or_insert_with(|| State {
            layout,
            tails: BTreeSet::new(),
        });
        if state.layout.structural() != layout.structural() {
            return Err(WireError::ControlFlow);
        }
        let previous = state.layout.strings;
        state.layout.strings =
            Self::join_strings(&mut self.strings, self.budget, previous, layout.strings)?;
        let new_tail = state.tails.insert(tail);
        if previous != state.layout.strings {
            *self.budget = self
                .budget
                .checked_sub(state.tails.len())
                .ok_or(WireError::Bounds)?;
            for &tail in &state.tails {
                self.queue.push((pc, state.layout, tail));
            }
        } else if new_tail {
            *self.budget = self.budget.checked_sub(1).ok_or(WireError::Bounds)?;
            self.queue.push((pc, state.layout, tail));
        }
        self.max_operands = self.max_operands.max(layout.operands);
        Ok(())
    }

    fn join_strings(
        strings: &mut Slots<usize>,
        budget: &mut usize,
        mut a: usize,
        mut b: usize,
    ) -> Result<usize, WireError> {
        let mut suffix = Vec::new();
        // The sparse prefixes are interned. Once both cursors agree, all
        // remaining positions are already shared by both incoming edges.
        while a != b && a != 0 && b != 0 {
            *budget = budget.checked_sub(1).ok_or(WireError::Bounds)?;
            let (a_parent, a_slot) = strings.pop(a).unwrap();
            let (b_parent, b_slot) = strings.pop(b).unwrap();
            if a_slot == b_slot {
                suffix.push(a_slot);
            }
            if a_slot >= b_slot {
                a = a_parent;
            }
            if b_slot >= a_slot {
                b = b_parent;
            }
        }
        let shared = if a == b { a } else { 0 };
        Ok(suffix
            .into_iter()
            .rev()
            .fold(shared, |parent, slot| strings.push(parent, slot)))
    }

    fn string_prefix(&self, mut strings: usize, depth: usize) -> usize {
        while let Some((parent, slot)) = self.strings.pop(strings) {
            if slot < depth {
                break;
            }
            strings = parent;
        }
        strings
    }

    fn trim_strings(&self, incoming: Layout, base: Layout) -> Layout {
        Layout {
            strings: self.string_prefix(incoming.strings, base.operands),
            ..base
        }
    }

    fn take_strings(&self, op: &Op, layout: &mut Layout, take: usize) -> Result<(), WireError> {
        let floor = layout.operands - take;
        let prefix = self.string_prefix(layout.strings, floor);
        if matches!(op, Op::TemplateConcat(_))
            && self.strings.depth(layout.strings) - self.strings.depth(prefix) != take
        {
            return Err(WireError::ControlFlow);
        }
        if !matches!(op, Op::Dup | Op::Dup2 | Op::JumpIfNotNullish(_)) {
            layout.strings = prefix;
        }
        Ok(())
    }

    fn give_strings(&mut self, op: &Op, layout: &mut Layout) {
        match op {
            Op::String(_) | Op::TemplateToString | Op::TemplateConcat(_) => {
                layout.strings = self.strings.push(layout.strings, layout.operands);
            }
            Op::Dup | Op::Dup2 => {
                let floor = layout.operands - if matches!(op, Op::Dup) { 1 } else { 2 };
                let top = self.strings.pop(layout.strings);
                if top.is_some_and(|(_, slot)| slot == floor)
                    || top
                        .and_then(|(parent, _)| self.strings.pop(parent))
                        .is_some_and(|(_, slot)| slot == floor)
                {
                    layout.strings = self.strings.push(layout.strings, layout.operands);
                }
                if matches!(op, Op::Dup2) && top.is_some_and(|(_, slot)| slot == floor + 1) {
                    layout.strings = self.strings.push(layout.strings, layout.operands + 1);
                }
            }
            _ => {}
        }
    }

    fn depth(&self, scope: Option<usize>) -> usize {
        scope.map_or(0, |id| self.scopes[id].unwrap().depth)
    }

    fn private_floor(&self, path: usize) -> usize {
        self.private.pop(path).map_or(0, |(_, slot)| slot.floor)
    }

    fn private_prefix(&self, mut path: usize, pc: usize) -> usize {
        let wanted = self.structure.builder_paths[pc];
        while let Some((parent, slot)) = self.private.pop(path) {
            if Some(slot.begin) == wanted {
                return path;
            }
            path = parent;
        }
        0
    }

    fn retains_private(&self, mut path: usize, base: Layout) -> bool {
        if base.operands < self.private_floor(base.private) {
            return false;
        }
        while path != base.private {
            let Some((parent, slot)) = self.private.pop(path) else {
                return false;
            };
            // A departed literal's actual operand must be trimmed as well.
            if slot.role == PrivateRole::Literal && base.operands >= slot.floor {
                return false;
            }
            path = parent;
        }
        true
    }

    fn retains(&self, layout: Layout, base: Layout) -> bool {
        if layout.operands < base.operands
            || layout.completions < base.completions
            || !self.references.retains(layout.references, base.references)
            || !self.retains_private(layout.private, base)
            || !self.retains_expressions(layout.expressions, base)
        {
            return false;
        }
        let mut kinds = layout.kinds;
        while let Some((parent, (depth, _))) = self.kinds.pop(kinds) {
            if depth < base.operands {
                break;
            }
            kinds = parent;
        }
        if kinds != base.kinds {
            return false;
        }
        let mut top = layout.scope;
        let wanted = self.depth(base.scope);
        while top.is_some_and(|id| {
            self.depth(top) > wanted || Some(id) == self.parameter_scope && base.scope.is_none()
        }) {
            top = self.scopes[top.unwrap()].unwrap().parent;
        }
        top == base.scope
    }

    fn preserve_phase(&self, layout: Layout, path: PhasePath) -> Result<(), WireError> {
        if let Some(phase) = path {
            let mut base = self.bases[phase.region].ok_or(WireError::ControlFlow)?;
            let region = &self.structure.regions[phase.region];
            if phase.kind == Phase::Catch && (region.binding.is_some() || region.patterned_catch) {
                let binding = region.catch_entry.unwrap() + usize::from(region.patterned_catch);
                if self.scopes[binding].is_some() {
                    base.scope = Some(binding);
                }
            }
            if !self.retains(layout, base) {
                return Err(WireError::ControlFlow);
            }
        }
        Ok(())
    }

    fn loop_base(&self, id: usize) -> Result<Layout, WireError> {
        self.loop_bases
            .get(&id)
            .copied()
            .ok_or(WireError::ControlFlow)
    }

    fn preserve_loop(&self, layout: Layout, loop_path: Option<usize>) -> Result<(), WireError> {
        if let Some(id) = loop_path {
            let mut base = self.loop_base(id)?;
            base.completions += 1;
            if !self.retains(layout, base) {
                return Err(WireError::ControlFlow);
            }
        }
        Ok(())
    }

    fn open_scope(&mut self, pc: usize, layout: &mut Layout) -> Result<(), WireError> {
        let depth = self.depth(layout.scope) + 1;
        if depth > MAX_NESTING {
            return Err(WireError::Bounds);
        }
        self.scopes[pc] = Some(Scope {
            parent: layout.scope,
            depth,
        });
        layout.scope = Some(pc);
        Ok(())
    }

    fn consume_private(
        &self,
        pc: usize,
        op: &Op,
        layout: &mut Layout,
        derived: bool,
    ) -> Result<(usize, usize, Option<ExpressionSlot>), WireError> {
        use Op::*;
        if derived
            && private_intervals::leaves_private_expression(op)
            && self.extended_reference_depth(layout.expressions) != 0
            && !(self.structure.assignment_patterns && bindings::is_assignment_pattern_flow(op))
        {
            return Err(WireError::ControlFlow);
        }
        let (mut take, mut give) = operand_effect(op)?;
        if self.structure.super_spread_finishes.contains(&pc) {
            take += 1;
        }
        if derived {
            match op {
                SuperReference(_)
                | SuperGet(2)
                | PatternGetWithReference(_, _, PatternAssignmentReference::Super)
                | PatternObjectRestWithReference(_, PatternAssignmentReference::Super) => {
                    take += 1;
                    give += 1;
                }
                SuperGet(_) | SuperFinish(_) => take += 1,
                _ => {}
            }
        }
        let floor = self.private_floor(layout.private);
        let ordinary_floor = floor.max(self.expression_floor(layout.expressions));
        if matches!(
            op,
            SpreadAppend
                | SpreadIterate
                | ObjectLiteralDefine(_)
                | ObjectLiteralSpread
                | ObjectLiteralSetPrototype
        ) && (ordinary_floor != floor || layout.operands != floor + 1)
            || matches!(op, SpreadHoles(_) | SpreadEnd | ObjectLiteralEnd)
                && (ordinary_floor != floor || layout.operands != floor)
        {
            return Err(WireError::ControlFlow);
        }
        if matches!(
            op,
            ClassKey
                | ClassMethod { .. }
                | ClassField { .. }
                | ClassPrivateMethod { .. }
                | ClassPrivateField { .. }
                | ClassStaticBlock(_)
                | ClassEnd
                | DerivedClassHeritage
        ) {
            let (_, slot) = self
                .private
                .pop(layout.private)
                .ok_or(WireError::ControlFlow)?;
            let preformation = matches!(op, DerivedClassHeritage);
            let next_member = if preformation {
                0
            } else {
                self.structure.class_progress[pc]
            };
            if layout.scope != Some(slot.begin)
                || slot.role
                    != (PrivateRole::Class {
                        next_member,
                        preformation,
                    })
                || ordinary_floor != floor
                || layout.operands != floor + take
            {
                return Err(WireError::ControlFlow);
            }
        }
        let old_pair = self.consume_expression(pc, op, layout, take, ordinary_floor, derived)?;
        if matches!(op, SpreadEnd | ObjectLiteralEnd) {
            layout.private = self
                .private
                .pop(layout.private)
                .ok_or(WireError::ControlFlow)?
                .0;
        }
        Ok((take, give, old_pair))
    }

    fn transition_builder(
        &mut self,
        pc: usize,
        op: &Op,
        layout: &mut Layout,
        shadow: bool,
    ) -> Result<(), WireError> {
        use Op::*;
        match op {
            SpreadBegin(..) | ObjectLiteralBegin(_) => {
                let literal = matches!(op, ObjectLiteralBegin(_));
                layout.private = self.private.push(
                    layout.private,
                    PrivateSlot {
                        begin: pc,
                        floor: layout.operands + usize::from(literal),
                        role: if literal {
                            PrivateRole::Literal
                        } else {
                            PrivateRole::Spread
                        },
                    },
                );
            }
            ClassBegin { .. } | DerivedClassBegin { .. } => {
                if shadow {
                    layout.scope = Some(pc);
                } else {
                    self.open_scope(pc, layout)?;
                }
                layout.private = self.private.push(
                    layout.private,
                    PrivateSlot {
                        begin: pc,
                        floor: layout.operands,
                        role: PrivateRole::Class {
                            next_member: 0,
                            preformation: matches!(op, DerivedClassBegin { .. }),
                        },
                    },
                );
            }
            ClassMethod { .. }
            | ClassField { .. }
            | ClassPrivateMethod { .. }
            | ClassPrivateField { .. }
            | ClassStaticBlock(_)
            | DerivedClassHeritage => {
                let (parent, mut slot) = self
                    .private
                    .pop(layout.private)
                    .ok_or(WireError::ControlFlow)?;
                slot.role = PrivateRole::Class {
                    next_member: if matches!(op, DerivedClassHeritage) {
                        0
                    } else {
                        self.structure.class_progress[pc] + 1
                    },
                    preformation: false,
                };
                layout.private = self.private.push(parent, slot);
            }
            ClassEnd => {
                let (parent, slot) = self
                    .private
                    .pop(layout.private)
                    .ok_or(WireError::ControlFlow)?;
                layout.scope = if shadow {
                    let mut path = parent;
                    let mut scope = None;
                    while let Some((previous, ancestor)) = self.private.pop(path) {
                        if matches!(ancestor.role, PrivateRole::Class { .. }) {
                            scope = Some(ancestor.begin);
                            break;
                        }
                        path = previous;
                    }
                    scope
                } else {
                    self.scopes[slot.begin].unwrap().parent
                };
                layout.private = parent;
            }
            _ => {}
        }
        Ok(())
    }

    fn preserve_pattern(&self, layout: Layout, id: Option<usize>) -> Result<(), WireError> {
        if let Some(id) = id {
            let base = self.pattern_bases.get(&id).ok_or(WireError::ControlFlow)?;
            if !self.retains(layout, *base) {
                return Err(WireError::ControlFlow);
            }
        }
        Ok(())
    }

    // Pattern intervals cannot enclose a statement phase or a loop marker.
    // Their trim points therefore precede the inherited ordered phase/loop route.
    fn route_at(
        &mut self,
        pc: usize,
        include_pattern: bool,
        mut layout: Layout,
        tail: usize,
        kind: CompletionKind,
        target: Option<usize>,
    ) -> Result<(), WireError> {
        let mut pattern = self.structure.patterns[pc];
        if !include_pattern {
            pattern = pattern.and_then(|id| self.structure.patterns[id]);
        }
        while let Some(id) = pattern {
            self.preserve_pattern(layout, Some(id))?;
            layout = self.trim_strings(layout, self.pattern_bases[&id]);
            pattern = self.structure.patterns[id];
        }
        self.route(
            pc,
            (self.structure.paths[pc], self.structure.loops.paths[pc]),
            layout,
            tail,
            kind,
            target,
        )
    }

    fn record_close(
        &mut self,
        selector: CloseSelector,
        path: UnwindPath,
        layout: Layout,
        tail: usize,
    ) -> Result<(), WireError> {
        if selector.2 == CompletionKind::Normal {
            return Err(WireError::ControlFlow);
        }
        *self.budget = self.budget.checked_sub(1).ok_or(WireError::Bounds)?;
        let capture = self
            .close_captures
            .entry(selector)
            .or_insert_with(|| CloseCapture {
                path,
                state: State {
                    layout,
                    tails: BTreeSet::new(),
                },
            });
        if capture.path != path || capture.state.layout.structural() != layout.structural() {
            return Err(WireError::ControlFlow);
        }
        capture.state.layout.strings = Self::join_strings(
            &mut self.strings,
            self.budget,
            capture.state.layout.strings,
            layout.strings,
        )?;
        capture.state.tails.insert(tail);
        Ok(())
    }

    fn route(
        &mut self,
        origin: usize,
        (mut path, mut loop_path): UnwindPath,
        mut layout: Layout,
        mut tail: usize,
        mut kind: CompletionKind,
        mut target: Option<usize>,
    ) -> Result<(), WireError> {
        loop {
            let destination = target.map(|id| &self.structure.destinations[id]);
            if let Some(d) = destination {
                if self.structure.paths[d.offset] == path
                    && self.structure.loops.paths[d.offset] == loop_path
                {
                    let trim = Layout {
                        cursor: layout.cursor,
                        bound_formals: layout.bound_formals,
                        rest: layout.rest,
                        operands: d.operands,
                        strings: self.string_prefix(layout.strings, d.operands),
                        completions: d.completions,
                        scope: Some(d.scope),
                        private: self.private_prefix(layout.private, d.offset),
                        expressions: self.expression_prefix(layout.expressions, d.operands),
                        super_head: self.structure.super_heads[d.offset],
                        ..Layout::default()
                    };
                    if self.scopes[d.scope].is_none() || !self.retains(layout, trim) {
                        return Err(WireError::ControlFlow);
                    }
                    self.preserve_phase(trim, path)?;
                    self.preserve_loop(trim, loop_path)?;
                    return self.edge(d.offset, trim, tail);
                }
            }
            if let Some(id) = loop_path
                .filter(|&id| path.is_none_or(|phase| id > self.structure.phase_entry(phase)))
            {
                // Only yielded instructions can initiate ordinary abrupt dispatch.
                self.preserve_loop(layout, Some(id))?;
                layout = self.trim_strings(layout, self.loop_base(id)?);
                loop_path = self.structure.loops.paths[id];
                // IteratorClose can replace a departing non-Throw with Throw.
                let loop_kind = self.structure.loops.definitions[&id].kind;
                if loop_kind == LoopKind::ForAwait {
                    self.record_close((origin, id, kind, target), (path, loop_path), layout, tail)?;
                }
                if loop_kind != LoopKind::ForIn && kind != CompletionKind::Throw {
                    self.route(
                        origin,
                        (path, loop_path),
                        layout,
                        tail,
                        CompletionKind::Throw,
                        None,
                    )?;
                }
                continue;
            }
            let Some(phase) = path else {
                return if matches!(kind, CompletionKind::Return | CompletionKind::Throw)
                    && tail == 0
                {
                    Ok(())
                } else {
                    Err(WireError::ControlFlow)
                };
            };
            let region = &self.structure.regions[phase.region];
            let base = self.bases[phase.region].ok_or(WireError::ControlFlow)?;
            let base = self.trim_strings(layout, base);
            if !self.retains(layout, base) {
                return Err(WireError::ControlFlow);
            }
            if phase.kind == Phase::Try && kind == CompletionKind::Throw {
                if let Some(catch) = region.catch_entry {
                    return self.edge(catch, base, tail);
                }
            }
            if phase.kind != Phase::Finally {
                if let Some(finally) = region.finally_entry {
                    let signature = PendingSignature {
                        region: phase.region,
                        kind,
                        target,
                    };
                    let pending = self.pending.push(tail, signature);
                    return self.edge(finally, base, pending);
                }
            } else {
                let (parent, abandoned) = self.pending.pop(tail, phase.region)?;
                tail = parent;
                if kind == CompletionKind::Normal {
                    kind = abandoned.kind;
                    target = abandoned.target;
                }
            }
            layout = Layout {
                completions: base.completions - 1,
                ..base
            };
            path = self.structure.parents[phase.region];
            self.preserve_phase(layout, path)?;
            self.preserve_loop(layout, loop_path)?;
            if kind == CompletionKind::Normal {
                return self.edge(region.end, layout, tail);
            }
        }
    }
}

pub(super) struct VerifiedFlow {
    pub(super) max_operands: u16,
    pub(super) suspensions: SuspensionMap,
    pub(super) destination_depths: Vec<Option<usize>>,
    pub(super) canonical_super_keys: BTreeSet<usize>,
    pub(super) class_offsets: BTreeMap<usize, u32>,
    pub(super) class_method_owners: BTreeMap<usize, usize>,
    pub(super) object_literal_offsets: BTreeMap<usize, u32>,
    pub(super) spread_offsets: BTreeMap<usize, u32>,
    pub(super) loops: BTreeMap<usize, LoopInterval>,
}

pub(super) fn verify(
    ops: &[Op],
    regions: &[Region],
    destinations: &[Destination],
    context: FunctionContext<'_>,
    offsets: Option<&[u32]>,
    budget: &mut usize,
) -> Result<VerifiedFlow, WireError> {
    use Op::*;
    let structure = Structure::check(ops, regions, destinations, context)?;
    let has_async_loop = structure
        .loops
        .definitions
        .values()
        .any(|interval| interval.kind == LoopKind::ForAwait);
    let mut flow = Flow {
        structure,
        queue: Vec::new(),
        states: (0..ops.len()).map(|_| None).collect(),
        bases: vec![None; regions.len()],
        loop_bases: BTreeMap::new(),
        pattern_bases: BTreeMap::new(),
        kinds: Slots::new(),
        strings: Slots::new(),
        references: Slots::new(),
        private: Slots::new(),
        expressions: Slots::new(),
        canonical_super_keys: BTreeSet::new(),
        scopes: vec![None; ops.len() + usize::from(context.formals.is_some()) * 2],
        pending: Pending::default(),
        close_captures: BTreeMap::new(),
        budget,
        max_operands: 0,
        parameter_scope: context.formals.map(|_| ops.len()),
    };
    let mut initial = Layout::default();
    if context.formals.is_some() {
        flow.scopes[ops.len()] = Some(Scope {
            parent: None,
            depth: 0,
        });
        initial.scope = Some(ops.len());
    }
    flow.edge(0, initial, 0)?;
    let mut captures = BTreeMap::new();
    while let Some((pc, mut layout, tail)) = flow.queue.pop() {
        if flow.states[pc].as_ref().unwrap().layout.strings != layout.strings {
            continue;
        }
        if context
            .private_lexical_scopes
            .is_some_and(|scopes| scopes.flow_anchor(pc) != layout.scope)
        {
            return Err(WireError::ControlFlow);
        }
        let op = &ops[pc];
        let pattern = flow.structure.patterns[pc];
        let path = flow.structure.paths[pc];
        let loop_path = flow.structure.loops.paths[pc];
        let (take, give, old_pair) =
            flow.consume_private(pc, op, &mut layout, context.derived_receiver)?;
        if old_pair.is_some_and(|slot| {
            matches!(
                slot.role,
                Role::Super {
                    canonical: true,
                    ..
                }
            )
        }) {
            flow.canonical_super_keys.insert(pc);
        }
        let input = layout.operands;
        if context.has_templates {
            flow.take_strings(op, &mut layout, take)?;
        }
        flow.take_pattern_operands(op, &mut layout, take, context.derived_receiver)?;
        let mut formal_bind = false;
        if matches!(op, PatternBind) {
            let reference = flow.pop_binding_reference(&mut layout, None)?;
            if pc < flow.structure.body {
                match &ops[reference.resolve] {
                    PatternResolve(BindingMode::Initialize, name) => {
                        if layout.cursor == 0 && !layout.rest
                            || context.parameters.get(layout.bound_formals) != Some(name)
                        {
                            return Err(WireError::ControlFlow);
                        }
                        formal_bind = true;
                    }
                    PatternResolve(BindingMode::Assign, _) if context.has_assignment_patterns => {}
                    _ => return Err(WireError::ControlFlow),
                }
            }
        }
        if let SetNameReference(get) = op {
            flow.pop_binding_reference(&mut layout, Some(*get as usize))?;
        }
        // For JumpIfNotNullish, the temporary decrease checks that the tested
        // Value is above every protected floor; both edges retain the operand.
        if !matches!(op, Dup | Dup2) {
            layout.operands -= take;
        }
        let opens_catch_scope = path.is_some_and(|phase| {
            let region = &regions[phase.region];
            phase.kind == Phase::Catch
                && region.patterned_catch
                && region.catch_entry.is_some_and(|entry| entry + 1 == pc)
        });
        if !opens_catch_scope && !matches!(op, EnterTry(_) | CatchEntry(_) | FinallyEntry(_)) {
            flow.preserve_phase(layout, path)?;
        }
        if !matches!(op, ForOfStep | ForInStep | ForAwaitStep) {
            flow.preserve_loop(layout, loop_path)?;
        }
        if (layout.references != 0 || layout.kinds != 0)
            && matches!(
                op,
                EnterScope(_)
                    | LeaveScope
                    | EnterTry(_)
                    | ForOfHeadName(_)
                    | EndPhase(_)
                    | ForOfAcquire(_)
                    | ForInAcquire(_)
                    | ForInRepeat
                    | ForOfRepeat
                    | ForAwaitAcquire(_)
                    | ForAwaitRepeat
                    | Break(_)
                    | Continue(_)
            )
        {
            return Err(WireError::ControlFlow);
        }
        flow.preserve_pattern(layout, pattern)?;
        if can_throw(op, has_async_loop)
            || context.derived_receiver && matches!(op, This)
            || context.public_class_elements && matches!(op, ClassEnd)
        {
            flow.route_at(
                pc,
                !matches!(op, PatternEnd),
                layout,
                tail,
                CompletionKind::Throw,
                None,
            )?;
        }
        flow.transition_builder(pc, op, &mut layout, false)?;
        layout.bound_formals += usize::from(formal_bind);
        match op {
            EnterScope(_) | InstantiateBody(..) => {
                if matches!(op, InstantiateBody(..))
                    && context
                        .formals
                        .is_some_and(|formals| formals.contains_expression)
                {
                    flow.open_scope(ops.len() + 1, &mut layout)?;
                }
                flow.open_scope(pc, &mut layout)?;
            }
            LeaveScope | ForOfHeadName(_) => {
                let scope = layout
                    .scope
                    .filter(|&scope| scope != flow.structure.body && scope < ops.len())
                    .ok_or(WireError::ControlFlow)?;
                layout.scope = flow.scopes[scope].unwrap().parent;
                if matches!(op, ForOfHeadName(_)) {
                    let EnterScope(bindings) = &ops[scope] else {
                        return Err(WireError::ControlFlow);
                    };
                    if bindings.is_empty()
                        || bindings.iter().any(|b| !b.mutable)
                        || (!context.has_patterns && bindings.len() != 1)
                    {
                        return Err(WireError::ControlFlow);
                    }
                    if context.has_patterns
                        && (scope + 1 != pc
                            || !matches!(
                                ops.get(pc + 1),
                                Some(ForOfAcquire(_) | ForInAcquire(_) | ForAwaitAcquire(_))
                            )
                            || !matches!(ops.get(pc + 3), Some(EnterScope(head))
                                if bindings.iter().map(|b| &b.name).eq(head.iter().map(|b| &b.name))))
                    {
                        return Err(WireError::ControlFlow);
                    }
                    flow.preserve_phase(layout, path)?;
                    flow.preserve_loop(layout, loop_path)?;
                    flow.route(
                        pc,
                        (path, loop_path),
                        layout,
                        tail,
                        CompletionKind::Throw,
                        None,
                    )?;
                }
            }
            PatternAcquire(_) => {
                flow.pattern_bases.insert(pc, layout);
            }
            PatternEnd => {
                let base = flow.pattern_bases[&pattern.unwrap()];
                if (Layout {
                    bound_formals: base.bound_formals,
                    ..layout
                })
                .structural()
                    != base.structural()
                {
                    return Err(WireError::ControlFlow);
                }
            }
            PatternObject => {
                layout.kinds = flow
                    .kinds
                    .push(layout.kinds, (input - 1, PatternOperandKind::CheckedSource));
            }
            PatternKey => {
                layout.kinds = flow
                    .kinds
                    .push(layout.kinds, (input - 1, PatternOperandKind::PropertyKey));
            }
            PatternGet(_, true) | PatternGetWithReference(_, true, _) => {
                let key = layout.operands; // The key is reinserted before any held reference.
                layout.kinds = flow
                    .kinds
                    .push(layout.kinds, (key, PatternOperandKind::PropertyKey));
            }
            GetNameReference(_) => {
                flow.push_compound_reference(&mut layout, pc, offsets.map_or(0, |o| o[pc]))?;
            }
            PatternResolve(mode, name) => {
                if flow.references.depth(layout.references) >= MAX_NESTING {
                    return Err(WireError::Bounds);
                }
                let explicit_scope = if *mode == BindingMode::Initialize {
                    let scope = layout.scope.ok_or(WireError::ControlFlow)?;
                    let has_cell = match ops.get(scope) {
                        Some(InstantiateBody(bindings, ..) | EnterScope(bindings)) => {
                            bindings.iter().any(|binding| binding.name == *name)
                        }
                        None if scope == ops.len() => {
                            context.parameters.iter().any(|parameter| parameter == name)
                        }
                        _ => false,
                    };
                    if !has_cell {
                        return Err(WireError::ControlFlow);
                    }
                    Some(scope)
                } else {
                    if pc < flow.structure.body && !context.has_assignment_patterns {
                        return Err(WireError::ControlFlow);
                    }
                    None
                };
                layout.references = flow.references.push(
                    layout.references,
                    BindingReference {
                        compound: false,
                        resolve: pc,
                        byte_offset: offsets.map_or(0, |offsets| offsets[pc]),
                        explicit_scope,
                    },
                );
            }
            FormalValue => {
                let formals = context.formals.ok_or(WireError::ControlFlow)?;
                if layout.cursor >= formals.fixed
                    || layout.rest
                    || layout.operands != 0
                    || flow.references.depth(layout.references) > 1
                    || pattern.is_some()
                {
                    return Err(WireError::ControlFlow);
                }
                layout.cursor += 1;
            }
            FormalRest => {
                let formals = context.formals.ok_or(WireError::ControlFlow)?;
                if !formals.has_rest
                    || layout.cursor != formals.fixed
                    || layout.rest
                    || layout.operands != 0
                    || flow.references.depth(layout.references) > 1
                    || pattern.is_some()
                {
                    return Err(WireError::ControlFlow);
                }
                layout.rest = true;
            }
            FinishFormals => {
                let formals = context.formals.ok_or(WireError::ControlFlow)?;
                if layout.cursor != formals.fixed
                    || layout.rest != formals.has_rest
                    || layout.bound_formals != context.parameters.len()
                    || layout.operands != 0
                    || layout.references != 0
                    || pattern.is_some()
                {
                    return Err(WireError::ControlFlow);
                }
                layout.cursor = 0;
                layout.bound_formals = 0;
                layout.rest = false;
            }
            ForOfAcquire(_) | ForInAcquire(_) | ForAwaitAcquire(_) => {
                flow.route(
                    pc,
                    (path, loop_path),
                    layout,
                    tail,
                    CompletionKind::Throw,
                    None,
                )?;
                flow.loop_bases.insert(pc, layout);
                let sites = flow.structure.loops.definitions[&pc];
                if sites.kind == LoopKind::ForIn {
                    flow.edge(sites.exit, layout, tail)?;
                }
                for sink in [sites.continue_entry, sites.exit] {
                    let ReceiveTransfer(id, kind) = ops[sink] else {
                        unreachable!()
                    };
                    let dest = &destinations[id as usize];
                    if layout.scope != Some(dest.scope)
                        || layout.operands != dest.operands
                        || dest.completions
                            != layout.completions + usize::from(kind == TransferKind::Continue)
                    {
                        return Err(WireError::ControlFlow);
                    }
                }
            }
            ForOfStep | ForInStep | ForAwaitStep => {
                let id = loop_path.unwrap();
                if layout.structural() != flow.loop_base(id)?.structural() {
                    return Err(WireError::ControlFlow);
                }
                if matches!(op, ForAwaitStep) && offsets.is_some() {
                    captures.insert(pc, layout);
                }
                let parent = flow.structure.loops.paths[id];
                flow.route(
                    pc,
                    (path, parent),
                    layout,
                    tail,
                    CompletionKind::Throw,
                    None,
                )?;
                flow.edge(flow.structure.loops.definitions[&id].exit, layout, tail)?;
                layout.operands += 1;
                layout.completions += 1;
                flow.edge(pc + 1, layout, tail)?;
                continue;
            }
            ForOfRepeat | ForInRepeat | ForAwaitRepeat => {
                let id = loop_path.unwrap();
                layout.completions -= 1;
                if layout.structural() != flow.loop_base(id)?.structural() {
                    return Err(WireError::ControlFlow);
                }
                flow.edge(flow.structure.loops.definitions[&id].step, layout, tail)?;
                continue;
            }
            EnterTry(id) => {
                layout.completions += 1;
                flow.bases[*id as usize] = Some(layout);
            }
            CatchEntry(id) => {
                if Some(layout.structural()) != flow.bases[*id as usize].map(Layout::structural) {
                    return Err(WireError::ControlFlow);
                }
                if regions[*id as usize].binding.is_some() {
                    flow.open_scope(pc, &mut layout)?;
                }
                if regions[*id as usize].patterned_catch {
                    layout.operands += 1;
                }
            }
            FinallyEntry(id) => {
                if Some(layout.structural()) != flow.bases[*id as usize].map(Layout::structural) {
                    return Err(WireError::ControlFlow);
                }
                flow.pending.pop(tail, *id as usize)?;
            }
            EndPhase(id) => {
                let phase = path.unwrap();
                let mut expected = flow.bases[*id as usize].ok_or(WireError::ControlFlow)?;
                if phase.kind == Phase::Catch {
                    if regions[*id as usize].binding.is_some() {
                        expected.scope = regions[*id as usize].catch_entry;
                    } else if regions[*id as usize].patterned_catch {
                        expected.scope = regions[*id as usize].catch_entry.map(|entry| entry + 1);
                    }
                }
                if layout.structural() != expected.structural() {
                    return Err(WireError::ControlFlow);
                }
                flow.route(
                    pc,
                    (path, loop_path),
                    layout,
                    tail,
                    CompletionKind::Normal,
                    None,
                )?;
            }
            Break(target) => flow.route(
                pc,
                (path, loop_path),
                layout,
                tail,
                CompletionKind::Break,
                Some(*target as usize),
            )?,
            Continue(target) => flow.route(
                pc,
                (path, loop_path),
                layout,
                tail,
                CompletionKind::Continue,
                Some(*target as usize),
            )?,
            Throw => flow.route_at(pc, true, layout, tail, CompletionKind::Throw, None)?,
            ReturnFunction | AsyncGeneratorReturn => {
                if layout.references != 0
                    || (path.is_none() && loop_path.is_none() && layout.operands != 0)
                {
                    return Err(WireError::ControlFlow);
                }
                if matches!(op, AsyncGeneratorReturn) {
                    flow.route_at(pc, true, layout, tail, CompletionKind::Return, None)?;
                    if offsets.is_some() {
                        captures.insert(pc, layout);
                    }
                } else {
                    flow.route(
                        pc,
                        (path, loop_path),
                        layout,
                        tail,
                        CompletionKind::Return,
                        None,
                    )?;
                }
            }
            ReturnScript => {
                if layout.structural()
                    != (Layout {
                        scope: Some(0),
                        ..Layout::default()
                    })
                {
                    return Err(WireError::ControlFlow);
                }
            }
            ReceiveTransfer(id, _) => {
                let d = &destinations[*id as usize];
                if layout.structural()
                    != (Layout {
                        operands: d.operands,
                        completions: d.completions,
                        scope: Some(d.scope),
                        private: layout.private,
                        expressions: layout.expressions,
                        super_head: layout.super_head,
                        ..Layout::default()
                    })
                {
                    return Err(WireError::ControlFlow);
                }
            }
            PushCompletion => layout.completions += 1,
            MergeCompletion => {
                layout.completions = layout
                    .completions
                    .checked_sub(1)
                    .ok_or(WireError::ControlFlow)?;
            }
            GeneratorStart | AsyncGeneratorStart => {
                if layout.scope != Some(flow.structure.body)
                    || layout.operands != 0
                    || layout.completions != 0
                    || layout.references != 0
                    || layout.kinds != 0
                    || layout.private != 0
                    || layout.expressions != 0
                    || layout.super_head.is_some()
                    || path.is_some()
                    || loop_path.is_some()
                    || pattern.is_some()
                    || tail != 0
                {
                    return Err(WireError::ControlFlow);
                }
                captures.insert(pc, layout);
            }
            Yield | YieldDelegate | AsyncGeneratorYield | AsyncGeneratorDelegate => {
                flow.route_at(pc, true, layout, tail, CompletionKind::Return, None)?;
                if offsets.is_some() {
                    captures.insert(pc, layout);
                }
            }
            Await if offsets.is_some() => {
                captures.insert(pc, layout);
            }
            _ => {}
        }
        if !matches!(op, CatchEntry(id) if regions[*id as usize].patterned_catch) {
            flow.preserve_phase(layout, path)?;
        }
        flow.preserve_loop(layout, loop_path)?;
        flow.produce_expression(pc, op, &mut layout, old_pair, context.derived_receiver)?;
        if context.has_templates {
            flow.give_strings(op, &mut layout);
        }
        layout.operands += give - if matches!(op, Dup | Dup2) { take } else { 0 };
        if falls_through(op) {
            flow.edge(pc + 1, layout, tail)?;
        }
        if let LogicalMemberBranch { target, .. } = op {
            let short = flow.logical_short_layout(pc, layout)?;
            flow.edge(*target as usize, short, tail)?;
        }
        if let Jump(target) | JumpIfFalse(target) | JumpIfTrue(target) | JumpIfNotNullish(target) =
            op
        {
            flow.edge(*target as usize, layout, tail)?;
        }
    }

    if context.has_derived_classes {
        flow.check_dead_private(ops, context.derived_receiver, context.public_class_elements)?;
    }

    if flow
        .structure
        .generator_start
        .is_some_and(|start| !captures.contains_key(&start))
    {
        return Err(WireError::ControlFlow);
    }

    let mut result = SuspensionMap::default();
    if let Some(offsets) = offsets {
        let pending = Arc::new(std::mem::take(&mut flow.pending.ids));
        result.phase_layouts.resize(regions.len() * 3, None);
        for (index, base) in flow.bases.iter().enumerate() {
            if let Some(base) = base {
                let parent = flow.structure.parents[index].map(PhaseId::index);
                for phase in [Phase::Try, Phase::Catch, Phase::Finally] {
                    let id = PhaseId {
                        region: index,
                        kind: phase,
                    };
                    result.phase_layouts[id.index()] = Some((
                        parent,
                        ActiveRegion {
                            region: index,
                            phase,
                            scope_depth: flow.depth(base.scope),
                            operand_depth: base.operands,
                            completion_depth: base.completions,
                        },
                    ));
                }
            }
        }
        for (&id, sites) in &mut flow.structure.loops.definitions {
            sites.byte_offset = offsets[id];
        }
        for &id in flow.structure.loops.definitions.keys() {
            if let Some(base) = flow.loop_bases.get(&id) {
                result.loop_layouts.insert(
                    id,
                    (
                        flow.structure.loops.paths[id],
                        ActiveLoop {
                            kind: flow.structure.loops.definitions[&id].kind,
                            acquire: id,
                            byte_offset: offsets[id],
                            scope_depth: flow.depth(base.scope),
                            operand_depth: base.operands,
                            completion_depth: base.completions,
                        },
                    ),
                );
            }
        }
        let record_states = if context.has_patterns {
            let mut state_budget = *flow.budget;
            let states = pattern_states::derive(ops, &flow, &mut state_budget)?;
            *flow.budget = state_budget;
            Some(states)
        } else {
            None
        };
        let mut recorded = Vec::new();
        for (pc, layout) in captures {
            let tails = std::mem::take(&mut flow.states[pc].as_mut().unwrap().tails);
            recorded.push((
                pc,
                pc,
                None,
                (flow.structure.paths[pc], flow.structure.loops.paths[pc]),
                layout,
                tails,
            ));
        }
        for (index, (selector, capture)) in std::mem::take(&mut flow.close_captures)
            .into_iter()
            .enumerate()
        {
            recorded.push((
                ops.len() + index,
                selector.0,
                Some(selector),
                capture.path,
                capture.state.layout,
                capture.state.tails,
            ));
        }
        for (key, pc, close, (phase_path, loop_path), layout, tails) in recorded {
            if layout.strings != 0 {
                let strings = flow.strings.materialize(layout.strings);
                *flow.budget = flow
                    .budget
                    .checked_sub(strings.len())
                    .ok_or(WireError::Bounds)?;
                result.string_layouts.insert(key, strings);
            }
            if layout.expressions != 0 {
                let expressions = flow.expression_operands(layout.expressions);
                *flow.budget = flow
                    .budget
                    .checked_sub(expressions.len())
                    .ok_or(WireError::Bounds)?;
                result.expression_layouts.insert(key, expressions);
            }
            if layout.private != 0 {
                *flow.budget = flow
                    .budget
                    .checked_sub(flow.private.depth(layout.private))
                    .ok_or(WireError::Bounds)?;
                let mut spreads = Vec::new();
                let mut literals = Vec::new();
                let mut classes = Vec::new();
                for slot in flow.private.materialize(layout.private) {
                    let begin = slot.begin;
                    let byte_offset = offsets[begin];
                    match ops[begin] {
                        SpreadBegin(kind, end) => spreads.push(ActiveSpread {
                            begin,
                            end: end as usize,
                            byte_offset,
                            kind,
                            base: slot.floor,
                        }),
                        ObjectLiteralBegin(end) => literals.push(ActiveObjectLiteral {
                            begin,
                            end: end as usize,
                            byte_offset,
                            operand: slot.floor - 1,
                        }),
                        ClassBegin { end, .. } | DerivedClassBegin { end, .. } => {
                            let PrivateRole::Class {
                                next_member,
                                preformation,
                            } = slot.role
                            else {
                                unreachable!()
                            };
                            classes.push(ActiveClass {
                                opener: begin,
                                end: end as usize,
                                byte_offset,
                                next_member,
                                preformation,
                                operand_floor: slot.floor,
                                scope_depth: flow.depth(Some(begin)),
                            });
                        }
                        _ => unreachable!(),
                    }
                }
                if !classes.is_empty() {
                    result.class_layouts.insert(key, classes);
                }
                if !spreads.is_empty() {
                    result.spread_layouts.insert(key, spreads);
                }
                if !literals.is_empty() {
                    result.object_literal_layouts.insert(key, literals);
                }
            }
            if let Some(states) = &record_states {
                let mut patterns = Vec::new();
                let mut current = if close.is_some() {
                    None
                } else {
                    flow.structure.patterns[pc]
                };
                while let Some(id) = current {
                    patterns.push(id);
                    current = flow.structure.patterns[id];
                }
                patterns.reverse();
                let slot_count = flow.references.depth(layout.references)
                    + flow.kinds.depth(layout.kinds)
                    + patterns.len();
                *flow.budget = flow
                    .budget
                    .checked_sub(slot_count)
                    .ok_or(WireError::Bounds)?;
                let metadata = BindingSuspension {
                    references: flow.references.materialize(layout.references),
                    operands: flow.kinds.materialize(layout.kinds),
                    patterns: patterns
                        .into_iter()
                        .enumerate()
                        .map(|(index, id)| {
                            let base = flow.pattern_bases[&id];
                            let (may_be_open, may_be_done) = states[pc].get(index);
                            ActivePattern {
                                acquire: id,
                                byte_offset: offsets[id],
                                scope_depth: flow.depth(base.scope),
                                operand_depth: base.operands,
                                completion_depth: base.completions,
                                reference_depth: flow.references.depth(base.references),
                                may_be_open,
                                may_be_done,
                            }
                        })
                        .collect(),
                };
                if slot_count != 0 {
                    result.binding_layouts.insert(key, metadata);
                }
            }
            if let Some(id) = loop_path {
                result.loop_paths.insert(key, id);
            }
            let site = Suspension {
                op_index: pc,
                requires_empty_completion: close.is_some()
                    || matches!(ops[pc], GeneratorStart | AsyncGeneratorStart),
                byte_offset: offsets[pc],
                operand_count: layout.operands,
                saved_completion_count: layout.completions,
                scope: layout.scope,
            };
            if let Some(selector) = close {
                result.close_sites.insert(selector, (key, site));
            } else {
                result.sites.push(site);
            }
            result.protected.insert(
                key,
                (
                    phase_path.map(PhaseId::index),
                    PendingRelation {
                        nodes: Arc::clone(&pending),
                        tails: Arc::new(tails),
                    },
                ),
            );
        }
        for (op, slot) in flow.scopes.iter().enumerate() {
            if let Some(scope) = slot {
                if Some(op) != flow.parameter_scope {
                    result.scope_parents.insert(
                        op,
                        scope
                            .parent
                            .filter(|parent| Some(*parent) != flow.parameter_scope),
                    );
                }
            }
        }
    }
    let depths = destinations
        .iter()
        .map(|d| {
            flow.states[d.offset]
                .as_ref()
                .map(|state| flow.depth(state.layout.scope))
        })
        .collect();
    let spread_offsets = offsets.map_or_else(BTreeMap::new, |offsets| {
        ops.iter()
            .enumerate()
            .filter_map(|(pc, op)| matches!(op, SpreadBegin(..)).then_some((pc, offsets[pc])))
            .collect()
    });
    let object_literal_offsets = offsets.map_or_else(BTreeMap::new, |offsets| {
        ops.iter()
            .enumerate()
            .filter_map(|(pc, op)| matches!(op, ObjectLiteralBegin(_)).then_some((pc, offsets[pc])))
            .collect()
    });
    let class_offsets = offsets.map_or_else(BTreeMap::new, |offsets| {
        ops.iter()
            .enumerate()
            .filter_map(|(pc, op)| {
                matches!(
                    op,
                    ClassBegin { .. }
                        | DerivedClassBegin { .. }
                        | ClassMethod { .. }
                        | ClassField { .. }
                        | ClassPrivateMethod { .. }
                        | ClassPrivateField { .. }
                        | ClassStaticBlock(_)
                )
                .then_some((pc, offsets[pc]))
            })
            .collect()
    });
    Ok(VerifiedFlow {
        class_offsets,
        class_method_owners: flow.structure.class_method_owners,
        max_operands: flow.max_operands as u16,
        suspensions: result,
        destination_depths: depths,
        spread_offsets,
        object_literal_offsets,
        canonical_super_keys: flow.canonical_super_keys,
        loops: flow.structure.loops.definitions,
    })
}
