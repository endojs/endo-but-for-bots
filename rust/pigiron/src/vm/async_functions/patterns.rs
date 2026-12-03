//! Capture and restore binding and assignment pattern state at verified suspension sites.

use crate::compiler::{AwaitSite, BindingMode, Op, PatternOperandKind};
use crate::heap::continuation::{
    ReferenceBase, SuspendedLoop, SuspendedPattern, SuspendedReference, SuspensionId,
};
use crate::heap::{ObjectId, Value};
use crate::store::StoreGroup;
use crate::vm::iterators::IteratorRecord;
use crate::vm::patterns::{BindingBase, LivePattern, LiveReference};
use crate::vm::{invalid_code, lexical_key, scoped_key, Vm, VmResult};

pub(super) fn check_operands(site: &AwaitSite, operands: &[Value]) -> VmResult<()> {
    super::super::template_literals::check_string_operands(site, operands)?;
    for &(index, kind) in &site.operand_kinds {
        let value = operands
            .get(index)
            .ok_or_else(|| invalid_code("missing binding operand"))?;
        let valid = match kind {
            PatternOperandKind::CheckedSource => !matches!(value, Value::Null | Value::Undefined),
            PatternOperandKind::PropertyKey => matches!(
                value,
                Value::String(_) | Value::Symbol(_) | Value::DynamicSymbol(_)
            ),
        };
        if !valid {
            return Err(invalid_code("unexpected binding operand kind"));
        }
    }
    Ok(())
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn capture_patterns(
        &mut self,
        site: &AwaitSite,
        id: SuspensionId,
    ) -> VmResult<(Vec<SuspendedPattern>, Vec<SuspendedReference>)> {
        let generator = id.is_generator();
        check_operands(site, &self.frame.operands)?;
        if self.frame.patterns.len() != site.active_patterns.len()
            || self.frame.references.len() != site.binding_references.len()
        {
            return Err(invalid_code("binding state differs from verified Await"));
        }
        let mut patterns = Vec::with_capacity(site.active_patterns.len());
        for (live, layout) in std::mem::take(&mut self.frame.patterns)
            .into_iter()
            .zip(&site.active_patterns)
        {
            self.charge(1)?;
            if live.acquire != layout.acquire
                || live.scope_depth != self.frame.protected.scope_prefix + layout.scope_depth
                || live.operand_depth != layout.operand_depth
                || live.completion_depth != layout.completion_depth
                || live.reference_depth != layout.reference_depth
            {
                return Err(invalid_code("incorrect binding iterator layout at capture"));
            }
            if live.iterator.done {
                if !layout.may_be_done {
                    return Err(invalid_code("unexpected completed binding iterator"));
                }
                patterns.push(SuspendedPattern::Done {
                    acquire_offset: layout.byte_offset,
                });
            } else {
                if !layout.may_be_open {
                    return Err(invalid_code("unexpected open binding iterator"));
                }
                for value in [&live.iterator.iterator, &live.iterator.next] {
                    if !generator {
                        self.charge(1)?;
                    }
                    if let Value::String(units) = value {
                        self.charge_units(units.len())?;
                    }
                }
                if matches!(live.iterator.next, Value::BigInt(_)) {
                    use crate::heap::continuation::{pattern_key, FOR_OF_PREFIX_BYTES};
                    let point = pattern_key(id, patterns.len() as u32);
                    self.meter_bigint_iterator_write(&point, &live.iterator, FOR_OF_PREFIX_BYTES)?;
                }
                patterns.push(SuspendedPattern::Open(SuspendedLoop {
                    acquire_offset: layout.byte_offset,
                    adapted: false,
                    iterator: live.iterator.iterator,
                    next: live.iterator.next,
                }));
            }
        }
        let mut references = Vec::with_capacity(site.binding_references.len());
        for (live, verified) in std::mem::take(&mut self.frame.references)
            .into_iter()
            .zip(&site.binding_references)
        {
            self.charge(1)?;
            if live.resolve != verified.resolve || live.compound != verified.compound {
                return Err(invalid_code(
                    "incorrect binding reference layout at capture",
                ));
            }
            if verified.compound
                && !matches!(live.base, BindingBase::Scope(_) | BindingBase::Global)
            {
                return Err(invalid_code(
                    "invalid compound assignment reference base at capture",
                ));
            }
            let base = match live.base {
                BindingBase::Scope(scope) => {
                    if !generator {
                        self.charge(1)?;
                    }
                    ReferenceBase::Scope(scope)
                }
                BindingBase::Global => ReferenceBase::Global,
                BindingBase::Unresolvable => ReferenceBase::Unresolvable,
                BindingBase::ScriptLexical
                    if id.supports_script_lexical_reference(self.profile) =>
                {
                    ReferenceBase::ScriptLexical
                }
                BindingBase::ScriptLexical => {
                    return Err(invalid_code("Script lexical reference in async activation"))
                }
            };
            references.push(SuspendedReference {
                resolve_offset: verified.byte_offset,
                base,
            });
        }
        Ok((patterns, references))
    }

    pub(super) fn restore_patterns(
        &mut self,
        id: SuspensionId,
        prefix: usize,
        site: &AwaitSite,
    ) -> VmResult<Vec<LivePattern>> {
        let mut records = Vec::with_capacity(site.active_patterns.len());
        for (index, layout) in site.active_patterns.iter().enumerate() {
            self.charge(1)?;
            let encoded = if self.profile.supports_bigint_primitive() {
                use crate::heap::{
                    continuation::{pattern_key, FOR_OF_PREFIX_BYTES},
                    promise::MAX_VALUE_BYTES,
                    Heap,
                };
                let point = pattern_key(id, index as u32);
                let record = self
                    .read_bigint_record(
                        &point,
                        FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES,
                        |bytes| crate::vm::bigint::bigint_iterator_width(bytes, 5),
                    )?
                    .ok_or_else(|| invalid_code("missing suspended binding iterator"))?;
                Heap::<G>::decode_pattern_slot(record, layout.byte_offset)?
            } else {
                self.heap
                    .continuation_pattern(id, index as u32, layout.byte_offset)?
            };
            let iterator = match encoded {
                Some(bytes) if layout.may_be_open => {
                    if !id.is_generator() {
                        self.charge(1)?;
                    }
                    let iterator = self.heap.continuation_iterator_value(&bytes)?;
                    self.check_frame_value(Some(&iterator), id.is_generator())?;
                    if !id.is_generator() {
                        self.charge(1)?;
                    }
                    let next = self.heap.continuation_next_value(&bytes)?;
                    self.check_frame_value(Some(&next), id.is_generator())?;
                    IteratorRecord {
                        iterator,
                        next,
                        done: false,
                    }
                }
                None if layout.may_be_done => IteratorRecord {
                    iterator: Value::Undefined,
                    next: Value::Undefined,
                    done: true,
                },
                _ => {
                    return Err(invalid_code(
                        "binding iterator state disagrees with verified Await",
                    ))
                }
            };
            records.push(LivePattern {
                acquire: layout.acquire,
                scope_depth: prefix + layout.scope_depth,
                operand_depth: layout.operand_depth,
                completion_depth: layout.completion_depth,
                reference_depth: layout.reference_depth,
                iterator,
            });
        }
        Ok(records)
    }

    pub(super) fn restore_references(
        &mut self,
        id: SuspensionId,
        prefix: usize,
        compartment: u64,
        site: &AwaitSite,
        scopes: &[Option<ObjectId>],
        ops: &[Op],
    ) -> VmResult<Vec<LiveReference>> {
        let mut references = Vec::with_capacity(site.binding_references.len());
        for (index, layout) in site.binding_references.iter().enumerate() {
            self.charge(1)?;
            let base = self
                .heap
                .continuation_reference(id, index as u32, layout.byte_offset)?;
            let (mode, name) = match ops.get(layout.resolve) {
                Some(Op::GetNameReference(name)) if layout.compound => (BindingMode::Assign, name),
                Some(Op::PatternResolve(mode, name)) if !layout.compound => (*mode, name),
                _ => return Err(invalid_code("invalid binding resolve site")),
            };
            let explicit_scope = layout
                .explicit_scope
                .and_then(|opener| site.scope_entries.iter().position(|entry| *entry == opener))
                .and_then(|index| scopes.get(prefix + index))
                .copied()
                .flatten();
            let base = self.validate_reference(
                base,
                mode,
                name,
                layout.compound,
                explicit_scope,
                scopes,
                id.is_generator(),
                compartment,
            )?;
            references.push(LiveReference {
                compound: layout.compound,
                resolve: layout.resolve,
                base,
            });
        }
        Ok(references)
    }

    #[allow(clippy::too_many_arguments)]
    fn validate_reference(
        &mut self,
        base: ReferenceBase,
        mode: BindingMode,
        name: &str,
        compound: bool,
        explicit_scope: Option<ObjectId>,
        scopes: &[Option<ObjectId>],
        generator: bool,
        compartment: u64,
    ) -> VmResult<BindingBase> {
        if !generator && matches!(base, ReferenceBase::Scope(_)) {
            self.charge(1)?;
        }
        if mode == BindingMode::Initialize {
            if let (ReferenceBase::Scope(actual), Some(expected)) = (base, explicit_scope) {
                if actual == expected {
                    let cell = self.read_cell(scoped_key(actual, name))?;
                    if cell.is_some_and(|c| c.value.is_none()) {
                        return Ok(BindingBase::Scope(actual));
                    }
                }
            }
            return Err(invalid_code("invalid selected lexical initialization cell"));
        }
        // Bindings inside these scopes are stable across guest changes to global properties.
        for scope in scopes.iter().rev().flatten() {
            if !generator {
                self.charge(1)?;
            }
            if let Some(cell) = self.read_cell(scoped_key(*scope, name))? {
                return if base == ReferenceBase::Scope(*scope)
                    && (!compound || cell.value.is_some())
                {
                    Ok(BindingBase::Scope(*scope))
                } else {
                    Err(invalid_code(
                        "selected binding differs from nearest declarative cell",
                    ))
                };
            }
        }
        if compound && base != ReferenceBase::Global {
            return Err(invalid_code(
                "invalid compound assignment reference base at restore",
            ));
        }
        match base {
            ReferenceBase::Global => Ok(BindingBase::Global),
            ReferenceBase::Unresolvable => Ok(BindingBase::Unresolvable),
            ReferenceBase::ScriptLexical => {
                self.charge(1)?;
                if self.read_cell(lexical_key(compartment, name))?.is_some() {
                    Ok(BindingBase::ScriptLexical)
                } else {
                    Err(invalid_code("selected Script lexical cell is absent"))
                }
            }
            ReferenceBase::Scope(_) => Err(invalid_code("selected binding cell is absent")),
        }
    }
}
