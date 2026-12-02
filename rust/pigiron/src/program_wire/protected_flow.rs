//! Verify protected phase structure and the reachable abstract unwind machine.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use crate::compiler::{
    ActiveRegion, Binary as BinaryKind, CompletionKind, Destination, Op, PendingRelation,
    PendingSignature, Phase, Region, Suspension, SuspensionMap, TransferKind, Unary as UnaryKind,
};

use super::{flow::operand_effect, WireError};

const MAX_NESTING: usize = 256;
const MAX_SLOTS: usize = 1024;
pub(super) const MAX_STATES: usize = 1_048_576;

type PhasePath = Option<PhaseId>;

#[derive(Clone, Copy)]
pub(super) struct FunctionContext {
    pub(super) index: usize,
    pub(super) functions: usize,
    pub(super) is_async: bool,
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
}

impl<'a> Structure<'a> {
    fn check(
        ops: &[Op],
        regions: &'a [Region],
        destinations: &'a [Destination],
        context: FunctionContext,
    ) -> Result<Self, WireError> {
        use Op::*;
        if regions.len() > ops.len() || destinations.len() > ops.len() {
            return Err(WireError::Bounds);
        }
        if !matches!(ops.first(), Some(EnterScope(_) | InstantiateBody(..))) {
            return Err(WireError::ControlFlow);
        }
        let mut expected = vec![None; ops.len()];
        let mut previous = None;
        for (id, r) in regions.iter().enumerate() {
            if previous.is_some_and(|pc| pc >= r.try_entry)
                || r.end >= ops.len()
                || r.catch_entry.is_none() && r.finally_entry.is_none()
                || r.binding.is_some() && r.catch_entry.is_none()
                || !ordinary(&ops[r.end])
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
        };
        let mut path: PhasePath = None;
        let mut depth = 0;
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
                Await if !context.is_async => return Err(WireError::ControlFlow),
                EnterScope(names) if names.len() > MAX_SLOTS => return Err(WireError::Bounds),
                MakeFunction(id) if *id == 0 || *id as usize > context.functions => {
                    return Err(WireError::Format)
                }
                Call(_) | Construct(_) if operand_effect(op)?.0 > MAX_SLOTS => {
                    return Err(WireError::Bounds)
                }
                _ => {}
            }
        }

        let mut previous = None;
        for (id, d) in destinations.iter().enumerate() {
            if previous.is_some_and(|pc| pc >= d.offset)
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
                {
                    return Err(WireError::ControlFlow);
                }
            }
            if let Jump(target) | JumpIfFalse(target) | JumpIfTrue(target) = op {
                let to = *target as usize;
                if to == 0
                    || expected.get(to).ok_or(WireError::ControlFlow)?.is_some()
                    || result.paths[to] != result.paths[pc]
                {
                    return Err(WireError::ControlFlow);
                }
            }
            if falls_through(op) {
                let next = *result.paths.get(pc + 1).ok_or(WireError::ControlFlow)?;
                if result.paths[pc] != next
                    && !matches!(ops[pc + 1], EnterTry(id) if result.parents[id as usize] == result.paths[pc])
                {
                    return Err(WireError::ControlFlow);
                }
            }
        }
        Ok(result)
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
            | Op::Break(_)
            | Op::Continue(_)
            | Op::EndPhase(_)
    )
}

fn can_throw(op: &Op) -> bool {
    use Op::*;
    match op {
        Load(_)
        | ResolveTypeof(_)
        | Store(_)
        | Key
        | Get
        | UpdateName(..)
        | UpdateMember(_)
        | InstantiateBody(..)
        | Set
        | Delete
        | Call(_)
        | Construct(_)
        | DeclareGlobalFunction(_)
        | Await => true,
        Unary(operator) => matches!(operator, UnaryKind::Plus | UnaryKind::Minus),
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
    scopes: Vec<Option<Scope>>,
    pending: Pending,
    budget: &'a mut usize,
    max_operands: usize,
}

impl Flow<'_> {
    fn edge(&mut self, pc: usize, layout: Layout, tail: usize) -> Result<(), WireError> {
        let slot = self.states.get_mut(pc).ok_or(WireError::ControlFlow)?;
        if layout.operands > MAX_SLOTS || layout.completions > MAX_SLOTS {
            return Err(WireError::Bounds);
        }
        let state = slot.get_or_insert_with(|| State {
            layout,
            tails: BTreeSet::new(),
        });
        if state.layout != layout {
            return Err(WireError::ControlFlow);
        }
        if !state.tails.contains(&tail) {
            *self.budget = self.budget.checked_sub(1).ok_or(WireError::Bounds)?;
            state.tails.insert(tail);
            self.queue.push((pc, layout, tail));
            self.max_operands = self.max_operands.max(layout.operands);
        }
        Ok(())
    }

    fn depth(&self, scope: Option<usize>) -> usize {
        scope.map_or(0, |id| self.scopes[id].unwrap().depth)
    }

    fn retains(&self, layout: Layout, base: Layout) -> bool {
        if layout.operands < base.operands || layout.completions < base.completions {
            return false;
        }
        let mut top = layout.scope;
        let wanted = self.depth(base.scope);
        while self.depth(top) > wanted {
            top = self.scopes[top.unwrap()].unwrap().parent;
        }
        top == base.scope
    }

    fn preserve_phase(&self, layout: Layout, path: PhasePath) -> Result<(), WireError> {
        if let Some(phase) = path {
            let mut base = self.bases[phase.region].ok_or(WireError::ControlFlow)?;
            if phase.kind == Phase::Catch && self.structure.regions[phase.region].binding.is_some()
            {
                let binding = self.structure.regions[phase.region].catch_entry.unwrap();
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

    fn route(
        &mut self,
        mut path: PhasePath,
        mut layout: Layout,
        mut tail: usize,
        mut kind: CompletionKind,
        mut target: Option<usize>,
    ) -> Result<(), WireError> {
        loop {
            let destination = target.map(|id| &self.structure.destinations[id]);
            if let Some(d) = destination {
                if self.structure.paths[d.offset] == path {
                    let trim = Layout {
                        operands: d.operands,
                        completions: d.completions,
                        scope: Some(d.scope),
                    };
                    if self.scopes[d.scope].is_none() || !self.retains(layout, trim) {
                        return Err(WireError::ControlFlow);
                    }
                    self.preserve_phase(trim, path)?;
                    return self.edge(d.offset, trim, tail);
                }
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
            if kind == CompletionKind::Normal {
                return self.edge(region.end, layout, tail);
            }
        }
    }
}

pub(super) fn verify(
    ops: &[Op],
    regions: &[Region],
    destinations: &[Destination],
    context: FunctionContext,
    offsets: Option<&[u32]>,
    budget: &mut usize,
) -> Result<(u16, SuspensionMap, Vec<Option<usize>>), WireError> {
    use Op::*;
    let structure = Structure::check(ops, regions, destinations, context)?;
    let mut flow = Flow {
        structure,
        queue: Vec::new(),
        states: (0..ops.len()).map(|_| None).collect(),
        bases: vec![None; regions.len()],
        scopes: vec![None; ops.len()],
        pending: Pending::default(),
        budget,
        max_operands: 0,
    };
    flow.edge(0, Layout::default(), 0)?;
    let mut awaits = BTreeMap::new();
    while let Some((pc, mut layout, tail)) = flow.queue.pop() {
        let op = &ops[pc];
        let path = flow.structure.paths[pc];
        let (take, give) = operand_effect(op)?;
        if layout.operands < take {
            return Err(WireError::ControlFlow);
        }
        if !matches!(op, Dup | Dup2) {
            layout.operands -= take;
        }
        if !matches!(op, EnterTry(_) | CatchEntry(_) | FinallyEntry(_)) {
            flow.preserve_phase(layout, path)?;
        }
        if can_throw(op) {
            flow.route(path, layout, tail, CompletionKind::Throw, None)?;
        }
        match op {
            EnterScope(_) | InstantiateBody(..) => flow.open_scope(pc, &mut layout)?,
            LeaveScope => {
                let scope = layout
                    .scope
                    .filter(|&scope| scope != 0)
                    .ok_or(WireError::ControlFlow)?;
                layout.scope = flow.scopes[scope].unwrap().parent;
            }
            EnterTry(id) => {
                layout.completions += 1;
                flow.bases[*id as usize] = Some(layout);
            }
            CatchEntry(id) => {
                if Some(layout) != flow.bases[*id as usize] {
                    return Err(WireError::ControlFlow);
                }
                if regions[*id as usize].binding.is_some() {
                    flow.open_scope(pc, &mut layout)?;
                }
            }
            FinallyEntry(id) => {
                if Some(layout) != flow.bases[*id as usize] {
                    return Err(WireError::ControlFlow);
                }
                flow.pending.pop(tail, *id as usize)?;
            }
            EndPhase(id) => {
                let phase = path.unwrap();
                let mut expected = flow.bases[*id as usize].ok_or(WireError::ControlFlow)?;
                if phase.kind == Phase::Catch && regions[*id as usize].binding.is_some() {
                    expected.scope = regions[*id as usize].catch_entry;
                }
                if layout != expected {
                    return Err(WireError::ControlFlow);
                }
                flow.route(path, layout, tail, CompletionKind::Normal, None)?;
            }
            Break(target) => flow.route(
                path,
                layout,
                tail,
                CompletionKind::Break,
                Some(*target as usize),
            )?,
            Continue(target) => flow.route(
                path,
                layout,
                tail,
                CompletionKind::Continue,
                Some(*target as usize),
            )?,
            Throw => flow.route(path, layout, tail, CompletionKind::Throw, None)?,
            ReturnFunction => {
                if path.is_none() && layout.operands != 0 {
                    return Err(WireError::ControlFlow);
                }
                flow.route(path, layout, tail, CompletionKind::Return, None)?;
            }
            ReturnScript => {
                if layout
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
                if layout
                    != (Layout {
                        operands: d.operands,
                        completions: d.completions,
                        scope: Some(d.scope),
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
            Await if offsets.is_some() => {
                awaits.insert(pc, layout);
            }
            _ => {}
        }
        flow.preserve_phase(layout, path)?;
        layout.operands += give - if matches!(op, Dup | Dup2) { take } else { 0 };
        if falls_through(op) {
            flow.edge(pc + 1, layout, tail)?;
        }
        if let Jump(target) | JumpIfFalse(target) | JumpIfTrue(target) = op {
            flow.edge(*target as usize, layout, tail)?;
        }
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
        for (pc, layout) in awaits {
            result.sites.push(Suspension {
                op_index: pc,
                byte_offset: offsets[pc],
                operand_count: layout.operands,
                saved_completion_count: layout.completions,
                scope: layout.scope,
            });
            result.protected.insert(
                pc,
                (
                    flow.structure.paths[pc].map(PhaseId::index),
                    PendingRelation {
                        nodes: Arc::clone(&pending),
                        tails: Arc::new(std::mem::take(
                            &mut flow.states[pc].as_mut().unwrap().tails,
                        )),
                    },
                ),
            );
        }
        for (op, slot) in flow.scopes.iter().enumerate() {
            if let Some(scope) = slot {
                result.scope_parents.insert(op, scope.parent);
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
    Ok((flow.max_operands as u16, result, depths))
}
