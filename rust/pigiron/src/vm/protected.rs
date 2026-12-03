//! Concrete completion routing over verified protected-region metadata.

use std::collections::BTreeMap;

use crate::{
    compiler::{ActiveRegion, CompletionKind, PendingSignature, Phase, Region, ScriptProgram},
    heap::{
        continuation::{PendingCompletion, PendingKind},
        ObjectId, Value,
    },
    store::StoreGroup,
};

use super::{
    for_of::LoopRecord, invalid_code, iterators::is_guest_throw, Binding, GuestError, Stop, Vm,
    VmResult,
};

#[derive(Default)]
pub(super) struct ProtectedFrame {
    pub(super) scope_prefix: usize,
    pub(super) active: Vec<ActiveRegion>,
    pub(super) pending: Vec<PendingCompletion>,
    catch_value: Option<Value>,
    // Transient provenance for the typed error boundary of synchronous calls.
    // Suspendable frames preserve the actual error object across suspension.
    typed_errors: BTreeMap<ObjectId, GuestError>,
}

impl ProtectedFrame {
    pub(super) fn with_scope_prefix(scope_prefix: usize) -> Self {
        Self {
            scope_prefix,
            ..Self::default()
        }
    }

    pub(super) fn restore(
        scope_prefix: usize,
        active: Vec<ActiveRegion>,
        pending: Vec<PendingCompletion>,
    ) -> Self {
        Self {
            scope_prefix,
            active: active
                .into_iter()
                .map(|layout| with_scope_prefix(layout, scope_prefix))
                .collect(),
            pending,
            catch_value: None,
            typed_errors: BTreeMap::new(),
        }
    }
}

pub(super) fn with_scope_prefix(layout: ActiveRegion, scope_prefix: usize) -> ActiveRegion {
    ActiveRegion {
        scope_depth: layout.scope_depth + scope_prefix,
        ..layout
    }
}

pub(super) fn pending_signature(slot: &PendingCompletion) -> PendingSignature {
    let (kind, target) = match slot.kind {
        PendingKind::Normal => (CompletionKind::Normal, None),
        PendingKind::Return => (CompletionKind::Return, None),
        PendingKind::Throw => (CompletionKind::Throw, None),
        PendingKind::Break(target) => (CompletionKind::Break, Some(target as usize)),
        PendingKind::Continue(target) => (CompletionKind::Continue, Some(target as usize)),
    };
    PendingSignature {
        region: slot.region as usize,
        kind,
        target,
    }
}

fn transfer_target(kind: PendingKind) -> Option<usize> {
    match kind {
        PendingKind::Break(target) | PendingKind::Continue(target) => Some(target as usize),
        _ => None,
    }
}

fn phase_entry(region: &Region, phase: Phase) -> usize {
    match phase {
        Phase::Try => region.try_entry,
        Phase::Catch => region.catch_entry.expect("verified catch phase"),
        Phase::Finally => region.finally_entry.expect("verified finally phase"),
    }
}

fn contains(region: &Region, phase: Phase, instruction: usize) -> bool {
    let (start, end) = match phase {
        Phase::Try => (
            region.try_entry,
            region
                .catch_entry
                .or(region.finally_entry)
                .unwrap_or(region.end),
        ),
        Phase::Catch => (
            region.catch_entry.expect("verified catch entry"),
            region.finally_entry.unwrap_or(region.end),
        ),
        Phase::Finally => (
            region.finally_entry.expect("verified finally entry"),
            region.end,
        ),
    };
    (start..end).contains(&instruction)
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn enter_try(&mut self, region: u32) {
        self.frame
            .saved_completions
            .push(self.frame.completion.take());
        self.frame.protected.active.push(ActiveRegion {
            region: region as usize,
            phase: Phase::Try,
            scope_depth: self.frame.scopes.len(),
            operand_depth: self.frame.operands.len(),
            completion_depth: self.frame.saved_completions.len(),
        });
    }

    pub(super) fn enter_catch(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        region: u32,
    ) -> VmResult<()> {
        let value = self
            .frame
            .protected
            .catch_value
            .take()
            .ok_or_else(|| invalid_code("catch entered without a guest throw"))?;
        let region = &program.regions(function)[region as usize];
        if region.patterned_catch {
            return self.push(value);
        }
        if let Some(name) = &region.binding {
            self.enter_scope(
                &[Binding {
                    name: name.clone(),
                    mutable: true,
                }],
                false,
            )?;
            self.write_binding(name, value, true)?;
        }
        Ok(())
    }

    pub(super) fn end_phase(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        origin: usize,
        pc: &mut usize,
        region: u32,
    ) -> VmResult<Option<Value>> {
        let active = self
            .frame
            .protected
            .active
            .last()
            .copied()
            .filter(|active| active.region == region as usize)
            .ok_or_else(|| invalid_code("ending an inactive protected phase"))?;
        let mut value = self.frame.completion.take();
        let definition = &program.regions(function)[active.region];
        self.trim_private_regions_to(Some(phase_entry(definition, active.phase)))?;
        self.trim_phase(active, false, &mut value)?;
        let kind = if active.phase == Phase::Finally {
            let pending = self.pop_pending(active)?;
            value = pending.value;
            pending.kind
        } else {
            if let Some(entry) = definition.finally_entry {
                self.dispatch_finally(active, entry, pc, PendingKind::Normal, value)?;
                return Ok(None);
            }
            PendingKind::Normal
        };
        self.exit_region(&mut value)?;
        if kind == PendingKind::Normal {
            self.trim_private_regions_to(Some(definition.end))?;
            self.frame.completion = value;
            *pc = definition.end;
            Ok(None)
        } else {
            self.route_to_pc(program, function, origin, pc, kind, value)
        }
    }

    pub(super) fn route_guest_throw(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        origin: usize,
        pc: &mut usize,
        stop: Stop,
    ) -> VmResult<Option<Value>> {
        if matches!(stop, Stop::Abrupt(_))
            && is_guest_throw(&stop)
            && self.frame.protected.active.is_empty()
            && self.frame.loops.is_empty()
            && self.frame.patterns.is_empty()
        {
            // Keep the typed Script boundary for an unhandled runtime error.
            self.charge(1)?;
            self.trim_terminal()?;
            return Err(stop);
        }
        let value = self.throw_value(stop)?;
        self.route_to_pc(
            program,
            function,
            origin,
            pc,
            PendingKind::Throw,
            Some(value),
        )
    }

    pub(super) fn throw_value(&mut self, stop: Stop) -> VmResult<Value> {
        match stop {
            Stop::Throw(value) => Ok(value),
            Stop::Abrupt(error) if is_guest_throw(&stop) => {
                let value = self.guest_error_object(error)?;
                if self.frame.async_activation.is_none()
                    && self.frame.generator_activation.is_none()
                {
                    let Value::Object(id) = &value else {
                        return Err(invalid_code("guest error did not allocate an object"));
                    };
                    self.frame.protected.typed_errors.insert(*id, error);
                }
                Ok(value)
            }
            other => Err(other),
        }
    }

    pub(super) fn route_transfer(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        origin: usize,
        pc: &mut usize,
        kind: PendingKind,
    ) -> VmResult<Option<Value>> {
        let target = transfer_target(kind).ok_or_else(|| invalid_code("invalid transfer"))?;
        let destination = &program.destinations(function)[target];
        let value = if destination.accumulator.is_none() {
            self.frame.completion.take()
        } else {
            // An accumulator sink can leave both completion slots live.
            if let Some(Value::String(units)) = &self.frame.completion {
                self.charge_units(units.len())?;
            }
            self.frame.completion.clone()
        };
        self.route_to_pc(program, function, origin, pc, kind, value)
    }

    pub(super) fn route_to_pc(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        origin: usize,
        pc: &mut usize,
        mut kind: PendingKind,
        mut value: Option<Value>,
    ) -> VmResult<Option<Value>> {
        // Pattern intervals only enclose expression instructions. Any live
        // pattern is inside the current loop and protected phase.
        while !self.frame.patterns.is_empty() {
            self.charge(1)?;
            let mut pattern = self.pop_pattern()?;
            self.trim_private_regions_to(Some(pattern.acquire))?;
            self.trim(
                pattern.scope_depth,
                pattern.operand_depth,
                pattern.completion_depth,
                false,
                &mut value,
            )?;
            self.trim_references(pattern.reference_depth)?;
            if !matches!(kind, PendingKind::Return | PendingKind::Throw) {
                return Err(invalid_code("statement transfer from a binding pattern"));
            }
            (kind, value) = self.close_abrupt_iterator(&mut pattern.iterator, kind, value)?;
        }
        let destinations = program.destinations(function);
        let regions = program.regions(function);
        loop {
            let target = transfer_target(kind);
            let destination = target.map(|target| &destinations[target]);
            let active = self.frame.protected.active.last().copied();
            // Loop intervals and protected phases are nested. The later opener
            // identifies the innermost entry even when a try is in catch/finally.
            if let Some((acquire, scopes, operands, completions)) = self
                .frame
                .loops
                .last()
                .filter(|live| {
                    active.is_none_or(|phase| regions[phase.region].try_entry < live.acquire)
                })
                .map(|live| {
                    (
                        live.acquire,
                        live.scope_depth,
                        live.operand_depth,
                        live.completion_depth,
                    )
                })
            {
                self.charge(1)?;
                let layout = program
                    .loop_interval(function, acquire)
                    .ok_or_else(|| invalid_code("missing active loop layout"))?;
                if destination.is_some_and(|destination| {
                    (layout.step..layout.exit).contains(&destination.offset)
                }) {
                    break;
                }
                self.trim_private_regions_to(Some(acquire))?;
                // The saved loop value is the lowest discarded completion.
                // Transfers first inherit any value from an exited body list.
                self.trim(scopes, operands, completions, target.is_some(), &mut value)?;
                self.trim_references(0)?;
                let mut live = self.frame.loops.pop().expect("active loop record");
                let iterator = match &mut live.record {
                    LoopRecord::ForIn(cursor) => {
                        self.for_in_retire(cursor)?;
                        continue;
                    }
                    LoopRecord::AsyncIterator(..) => {
                        if value.is_none() && target.is_none() {
                            return Err(invalid_code(
                                "missing async iterator close completion value",
                            ));
                        }
                        let incoming = PendingCompletion {
                            region: layout.byte_offset,
                            kind,
                            value: Some(value.take().unwrap_or(Value::Undefined)),
                        };
                        self.frame.completion = None;
                        (kind, value) = self.start_for_await_close(
                            function,
                            origin,
                            layout.acquire,
                            &live.record,
                            incoming,
                        )?;
                        continue;
                    }
                    LoopRecord::ForOf(iterator) => iterator,
                };
                (kind, value) = self.close_abrupt_iterator(iterator, kind, value)?;
                continue;
            }

            let Some(active) = active else {
                break;
            };
            self.charge(1)?;
            let region = &regions[active.region];
            if destination
                .is_some_and(|destination| contains(region, active.phase, destination.offset))
            {
                break;
            }
            self.trim_private_regions_to(Some(phase_entry(region, active.phase)))?;
            self.trim_phase(active, target.is_some(), &mut value)?;
            if active.phase == Phase::Try && kind == PendingKind::Throw {
                if let Some(entry) = region.catch_entry {
                    self.trim_private_regions_to(Some(entry))?;
                    if let Some(Value::Object(id)) = &value {
                        self.frame.protected.typed_errors.remove(id);
                    }
                    self.frame.protected.catch_value = value;
                    self.frame
                        .protected
                        .active
                        .last_mut()
                        .expect("active region")
                        .phase = Phase::Catch;
                    self.frame.completion = None;
                    *pc = entry;
                    return Ok(None);
                }
            }
            if active.phase == Phase::Finally {
                let discarded = self.pop_pending(active)?;
                if discarded.kind == PendingKind::Throw {
                    if let Some(Value::Object(id)) = discarded.value {
                        self.frame.protected.typed_errors.remove(&id);
                    }
                }
            } else if let Some(entry) = region.finally_entry {
                self.dispatch_finally(active, entry, pc, kind, value)?;
                return Ok(None);
            }
            self.exit_region(&mut value)?;
        }
        self.charge(1)?;
        if let Some(target) = transfer_target(kind) {
            let destination = &destinations[target];
            let depth = program
                .destination_scope_depth(function, target)
                .ok_or_else(|| invalid_code("missing verified transfer scope"))?;
            let scope_depth = if function == 0 {
                depth
                    .checked_sub(1)
                    .ok_or_else(|| invalid_code("transfer leaves Script scope"))?
            } else {
                self.frame.protected.scope_prefix + depth
            };
            self.trim_private_regions_to(Some(destination.offset))?;
            self.trim(
                scope_depth,
                destination.operands,
                destination.completions,
                true,
                &mut value,
            )?;
            self.trim_references(0)?;
            if let Some(index) = destination.accumulator {
                if value.is_some() {
                    self.frame.saved_completions[index] = value;
                }
                // Ordinary execution after this sink still owns its current slot.
            } else if value.is_some() {
                self.frame.completion = value;
            }
            *pc = destination.offset;
            return Ok(None);
        }
        self.trim_terminal()?;
        match (kind, value) {
            (PendingKind::Return, Some(value)) => Ok(Some(value)),
            (PendingKind::Throw, Some(value)) => {
                if let Value::Object(id) = &value {
                    if let Some(error) = self.frame.protected.typed_errors.remove(id) {
                        return Err(Stop::Abrupt(error));
                    }
                }
                Err(Stop::Throw(value))
            }
            _ => Err(invalid_code("invalid terminal abrupt completion")),
        }
    }

    fn close_abrupt_iterator(
        &mut self,
        iterator: &mut super::iterators::IteratorRecord,
        kind: PendingKind,
        value: Option<Value>,
    ) -> VmResult<(PendingKind, Option<Value>)> {
        let completion = if kind == PendingKind::Throw {
            Err(Stop::Throw(
                value.ok_or_else(|| invalid_code("missing throw value"))?,
            ))
        } else {
            Ok(value)
        };
        match self.iterator_close(iterator, completion) {
            Ok(closed) => Ok((kind, closed)),
            Err(stop) => Ok((PendingKind::Throw, Some(self.throw_value(stop)?))),
        }
    }

    fn dispatch_finally(
        &mut self,
        active: ActiveRegion,
        entry: usize,
        pc: &mut usize,
        kind: PendingKind,
        value: Option<Value>,
    ) -> VmResult<()> {
        self.charge(1)?;
        self.trim_private_regions_to(Some(entry))?;
        self.frame.protected.pending.push(PendingCompletion {
            region: active.region as u32,
            kind,
            value,
        });
        self.frame
            .protected
            .active
            .last_mut()
            .expect("active region")
            .phase = Phase::Finally;
        self.frame.completion = None;
        *pc = entry;
        Ok(())
    }

    fn pop_pending(&mut self, active: ActiveRegion) -> VmResult<PendingCompletion> {
        self.charge(1)?;
        self.frame
            .protected
            .pending
            .pop()
            .filter(|slot| slot.region as usize == active.region)
            .ok_or_else(|| invalid_code("missing finally completion"))
    }

    fn exit_region(&mut self, value: &mut Option<Value>) -> VmResult<()> {
        self.charge(1)?;
        self.frame
            .saved_completions
            .pop()
            .ok_or_else(|| invalid_code("missing surrounding completion"))?;
        self.frame.protected.active.pop();
        if value.is_none() {
            *value = Some(Value::Undefined);
        }
        self.frame.completion = None;
        Ok(())
    }

    fn trim_phase(
        &mut self,
        active: ActiveRegion,
        merge: bool,
        value: &mut Option<Value>,
    ) -> VmResult<()> {
        self.trim(
            active.scope_depth,
            active.operand_depth,
            active.completion_depth,
            merge,
            value,
        )?;
        self.trim_references(0)
    }

    fn trim_terminal(&mut self) -> VmResult<()> {
        self.trim_private_regions_to(None)?;
        self.trim(self.frame.protected.scope_prefix, 0, 0, false, &mut None)?;
        self.trim_references(0)
    }

    fn trim_references(&mut self, depth: usize) -> VmResult<()> {
        if self.frame.references.len() < depth {
            return Err(invalid_code("binding reference trim exceeds active layout"));
        }
        while self.frame.references.len() > depth {
            if !self.frame.references.last().unwrap().compound {
                self.charge(1)?;
            }
            self.frame.references.pop();
        }
        Ok(())
    }

    fn trim(
        &mut self,
        scopes: usize,
        operands: usize,
        completions: usize,
        merge: bool,
        value: &mut Option<Value>,
    ) -> VmResult<()> {
        if self.frame.scopes.len() < scopes
            || self.frame.operands.len() < operands
            || self.frame.saved_completions.len() < completions
        {
            return Err(invalid_code("protected trim exceeds the active layout"));
        }
        if self
            .frame
            .spreads
            .last()
            .is_some_and(|spread| operands < spread.base)
        {
            return Err(invalid_code("protected trim crosses a live spread floor"));
        }
        if self
            .frame
            .object_literals
            .last()
            .is_some_and(|literal| operands <= literal.operand)
        {
            return Err(invalid_code(
                "protected trim crosses a live object literal floor",
            ));
        }
        if self.frame.classes.last().is_some_and(|slot| {
            let class = slot.get();
            operands < class.layout.operand_floor
                || scopes < self.frame.protected.scope_prefix + class.layout.scope_depth
        }) {
            return Err(invalid_code("protected trim crosses a live class floor"));
        }
        while self.frame.scopes.len() > scopes {
            self.charge(1)?;
            self.frame.scopes.pop();
        }
        while self.frame.operands.len() > operands {
            self.charge(1)?;
            self.frame.operands.pop();
        }
        while self.frame.saved_completions.len() > completions {
            self.charge(1)?;
            let previous = self
                .frame
                .saved_completions
                .pop()
                .expect("saved completion");
            if merge && value.is_none() {
                *value = previous;
            }
        }
        Ok(())
    }
}
