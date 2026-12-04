//! Private state of a reached suspension, checked through bounded point reads.

use std::collections::{BTreeMap, BTreeSet};

use pigiron_promise_jobs::ContinuationId;

use super::{
    corrupt, decode_value_for_profile, Object, ObjectId, PointKey, Proof, Reference, StoreError,
    Value,
};
use crate::{
    compiler::{
        ActiveClass, ActiveSpread, AwaitSite, BindingMode, LoopKind, Op, PatternOperandKind, Phase,
        SpreadKind,
    },
    heap::{
        classes::{
            class_builder_key, class_builder_owner_key, class_constructor_key, class_field_key,
            decode_class_field_key, ClassBuilder, ClassBuilderOwner, ClassConstructor,
            ClassLifecycle, MAX_CLASS_FIELD_KEY_BYTES,
        },
        continuation::{
            self, FrameLayout, ReferenceBase, SuspendedHeader, SuspensionId, FOR_OF_PREFIX_BYTES,
            PENDING_PREFIX_BYTES,
        },
        derived::{self, SavedHeritage},
        for_in::{self, ForInCursor, ForInOwner},
        object_key,
        promise::MAX_VALUE_BYTES,
        property,
        spread::{self, SpreadHeader, SpreadOwner},
    },
    vm::{
        closures::{arrow_this_key, closure_key, Closure, MAX_CLOSURE_BYTES},
        lexical_key, scoped_key, Cell,
    },
};

struct FrameValues {
    objects: Vec<Option<ObjectId>>,
    saved: Vec<bool>,
}

impl<'a, R, L> Proof<'a, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    pub(super) fn async_frame_slots(
        &mut self,
        frame: ContinuationId,
        header: SuspendedHeader,
    ) -> Result<(), StoreError> {
        let program = self.program(header.artifact)?;
        let close = (self.read)(
            &continuation::async_close_key(frame),
            if header.await_offset & continuation::ASYNC_CLOSE_BIT != 0 {
                PENDING_PREFIX_BYTES + 1 + MAX_VALUE_BYTES
            } else {
                0
            },
        )?;
        let (site, _) = continuation::async_frame_site(
            &program,
            self.profile,
            header.function as usize,
            header.await_offset,
            close.as_deref(),
        )?;
        if let Some(record) = close {
            self.frame_value(&record[PENDING_PREFIX_BYTES + 1..], true)?;
        }
        self.suspended_frame_slots(frame.into(), header.into(), &site)
    }

    pub(super) fn suspended_frame_slots(
        &mut self,
        id: SuspensionId,
        layout: FrameLayout,
        site: &AwaitSite,
    ) -> Result<(), StoreError> {
        let closure = self.frame_closure(layout)?;
        let program = self.program(layout.artifact)?;
        let function_index = layout.function as usize;
        let function = function_index
            .checked_sub(1)
            .and_then(|index| program.functions().get(index))
            .ok_or_else(|| corrupt("missing weak continuation function"))?;
        let callee = self.header(layout.callee)?;
        if !matches!(callee, Object::Function | Object::MethodFunction)
            || function.is_generator != id.is_generator()
            || function.is_async == matches!(id, SuspensionId::Generator(_))
            || layout.scope_count as usize != closure.scopes.len() + 1 + site.scope_entries.len()
            || layout.operand_count as usize != site.operand_count
            || layout.saved_completion_count as usize != site.saved_completion_count
        {
            return Err(corrupt(
                "weak continuation dimensions or function differ from verified site",
            ));
        }
        let step = layout.offset & continuation::ASYNC_CLOSE_BIT == 0
            && matches!(function.ops.get(site.op_index), Some(Op::ForAwaitStep));
        let mut scopes = Vec::new();
        let mut occupied = BTreeSet::new();
        for slot in 0..layout.scope_count {
            let record = self.require(&continuation::scope_key(id, slot), 9)?;
            let scope = continuation::decode_scope(&record)?;
            let position = slot as usize;
            let valid = if let Some(capture) = closure.scopes.get(position) {
                scope == Some(*capture)
            } else {
                match position.checked_sub(closure.scopes.len() + 1) {
                    Some(index) => {
                        let entry = site.scope_entries[index];
                        let occupied = match function.ops.get(entry) {
                            Some(Op::EnterScope(bindings) | Op::InstantiateBody(bindings, ..)) => {
                                !bindings.is_empty()
                            }
                            Some(
                                Op::ClassBegin { .. }
                                | Op::DerivedClassBegin { .. }
                                | Op::CatchEntry(_),
                            ) => true,
                            None if entry == function.ops.len() + 1
                                && function
                                    .formals
                                    .is_some_and(|formals| formals.contains_expression) =>
                            {
                                true
                            }
                            _ => return Err(corrupt("invalid weak continuation scope opener")),
                        };
                        occupied == scope.is_some()
                    }
                    None => scope.is_some(),
                }
            };
            if !valid || scope.is_some_and(|id| !occupied.insert(id)) {
                return Err(corrupt("invalid weak continuation lexical scope"));
            }
            if let Some(scope) = scope {
                let header = self.header(scope)?;
                let valid = matches!(header, Object::Ordinary)
                    || position < closure.scopes.len() && matches!(header, Object::DerivedScope);
                if !valid {
                    return Err(corrupt("invalid weak continuation lexical scope brand"));
                }
                self.pending.push(Reference::Scope(scope));
            }
            scopes.push(scope);
        }
        let canonical = matches!(id, SuspensionId::AsyncGenerator(_));
        let raw = self.require(&continuation::value_key(id, 0), MAX_VALUE_BYTES)?;
        let receiver = self.frame_value(&raw, canonical)?;
        if function.captures_derived_receiver {
            if receiver != Value::Undefined {
                return Err(corrupt("unexpected weak continuation derived receiver"));
            }
        } else if function.is_arrow {
            let raw = self.require(&arrow_this_key(layout.callee), MAX_VALUE_BYTES)?;
            let captured = self.frame_value(&raw, false)?;
            let same = match (&receiver, &captured) {
                (Value::Number(left), Value::Number(right)) => {
                    pigiron_object_descriptors::same_number(*left, *right)
                }
                _ => receiver == captured,
            };
            if !same {
                return Err(corrupt("mismatched weak continuation arrow receiver"));
            }
        }
        let values = self.frame_values(id, layout, site, step)?;
        self.specialized_frame_slots(id, layout, site, &scopes, values, step)
    }

    fn specialized_frame_slots(
        &mut self,
        id: SuspensionId,
        layout: FrameLayout,
        site: &AwaitSite,
        scopes: &[Option<ObjectId>],
        values: FrameValues,
        step: bool,
    ) -> Result<(), StoreError> {
        let for_in_count = site
            .active_loops
            .iter()
            .filter(|role| role.kind == LoopKind::ForIn)
            .count();
        let finally_regions: Vec<_> = site
            .active_regions
            .iter()
            .filter(|role| role.phase == Phase::Finally)
            .map(|role| role.region)
            .collect();
        let scope_prefix = scopes
            .len()
            .checked_sub(site.scope_entries.len())
            .ok_or_else(|| corrupt("missing weak continuation local scopes"))?;
        if layout.pending_count
            != self
                .profile
                .has_protected()
                .then_some(finally_regions.len() as u32)
            || layout.loop_count as usize != site.active_loops.len() - for_in_count
            || layout.for_in_count as usize != for_in_count
            || layout.pattern_count as usize != site.active_patterns.len()
            || layout.reference_count as usize != site.binding_references.len()
            || layout.spread_count as usize != site.active_spreads.len()
            || layout.literal_count as usize != site.active_object_literals.len()
            || layout.class_count
                != self
                    .profile
                    .supports_base_classes()
                    .then_some(site.active_classes.len() as u32)
        {
            return Err(corrupt(
                "weak continuation specialized dimensions differ from verified site",
            ));
        }
        let mut pending = Vec::new();
        for (slot, region) in (0..).zip(finally_regions) {
            let record = self.require(
                &continuation::pending_key(id, slot),
                PENDING_PREFIX_BYTES + 1 + MAX_VALUE_BYTES,
            )?;
            let (actual, kind) = continuation::pending_selector(&record)?;
            if actual as usize != region {
                return Err(corrupt("invalid weak continuation pending region"));
            }
            let value = continuation::optional_frame_payload(&record[PENDING_PREFIX_BYTES..])?
                .map(|bytes| self.frame_value(bytes, matches!(id, SuspensionId::AsyncGenerator(_))))
                .transpose()?;
            let completion = continuation::PendingCompletion {
                region: actual,
                kind,
                value,
            };
            completion.validate()?;
            pending.push(completion.signature());
        }
        if !site.allows_pending(&pending) {
            return Err(corrupt("invalid weak continuation pending completion"));
        }
        let mut iterator_slot = 0;
        let mut for_in_slot = 0;
        let mut name_bytes = 0;
        for (index, role) in site.active_loops.iter().enumerate() {
            let complete = if step && index + 1 == site.active_loops.len() {
                role.kind == LoopKind::ForAwait && values.saved.len() == role.completion_depth
            } else {
                values.saved.get(role.completion_depth) == Some(&true)
            };
            if !complete {
                return Err(corrupt("missing weak continuation loop completion"));
            }
            if role.kind == LoopKind::ForIn {
                name_bytes += self.frame_enumeration(id, for_in_slot, role.byte_offset)?;
                if name_bytes > for_in::MAX_ACTIVATION_NAME_BYTES {
                    return Err(corrupt(
                        "weak continuation enumeration name budget exceeded",
                    ));
                }
                for_in_slot += 1;
            } else {
                let key = continuation::for_of_key(id, iterator_slot);
                let body = self.require(&key, FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES)?;
                self.frame_iterator(
                    &body,
                    role.byte_offset,
                    role.kind == LoopKind::ForAwait,
                    matches!(id, SuspensionId::AsyncGenerator(_)),
                )?;
                iterator_slot += 1;
            }
        }
        for (slot, role) in (0..).zip(&site.active_patterns) {
            let raw = self.require(
                &continuation::pattern_key(id, slot),
                FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES,
            )?;
            if let [offset @ .., 1] = raw.as_slice() {
                if offset == role.byte_offset.to_be_bytes() && role.may_be_done {
                    continue;
                }
            }
            if !role.may_be_open {
                return Err(corrupt("unexpected open weak continuation binding pattern"));
            }
            self.frame_iterator(&raw, role.byte_offset, false, false)?;
        }
        let program = self.program(layout.artifact)?;
        let function = &program.functions()[(layout.function - 1) as usize];
        for (slot, role) in (0..).zip(&site.binding_references) {
            let raw = self.require(&continuation::reference_key(id, slot), 13)?;
            let base =
                continuation::decode_binding_reference(&raw, role.byte_offset, id, self.profile)?;
            let (mode, name) = match function.ops.get(role.resolve) {
                Some(Op::GetNameReference(name)) if role.compound => (BindingMode::Assign, name),
                Some(Op::PatternResolve(mode, name)) if !role.compound => (*mode, name),
                _ => return Err(corrupt("invalid weak continuation binding resolve site")),
            };
            let valid = if mode == BindingMode::Initialize {
                let explicit = role
                    .explicit_scope
                    .and_then(|opener| site.scope_entries.iter().position(|entry| *entry == opener))
                    .and_then(|position| scopes[scope_prefix + position]);
                match (base, explicit) {
                    (ReferenceBase::Scope(actual), Some(expected)) if actual == expected => self
                        .frame_cell(&scoped_key(actual, name))?
                        .is_some_and(|cell| cell.value.is_none()),
                    _ => false,
                }
            } else {
                self.frame_binding(base, name, role.compound, scopes, layout.home.0)?
            };
            if !valid {
                return Err(corrupt("invalid weak continuation binding reference"));
            }
        }
        self.frame_builders(id, layout, site, &values.objects, scopes, scope_prefix)
    }

    fn frame_binding(
        &mut self,
        base: ReferenceBase,
        name: &str,
        compound: bool,
        scopes: &[Option<ObjectId>],
        compartment: u64,
    ) -> Result<bool, StoreError> {
        for scope in scopes.iter().rev().flatten() {
            if let Some(cell) = self.frame_cell(&scoped_key(*scope, name))? {
                return Ok(
                    base == ReferenceBase::Scope(*scope) && (!compound || cell.value.is_some())
                );
            }
        }
        match base {
            ReferenceBase::Global => Ok(true),
            ReferenceBase::Unresolvable => Ok(!compound),
            ReferenceBase::ScriptLexical if !compound => {
                Ok(self.frame_cell(&lexical_key(compartment, name))?.is_some())
            }
            _ => Ok(false),
        }
    }

    fn frame_cell(&mut self, key: &PointKey) -> Result<Option<Cell>, StoreError> {
        let record = (self.read)(key, 1 + MAX_VALUE_BYTES)?;
        let cell = record
            .map(|raw| Cell::decode(&raw, self.profile))
            .transpose()?;
        if let Some(value) = cell.as_ref().and_then(|cell| cell.value.as_ref()) {
            self.enroll_frame_value(value);
        }
        Ok(cell)
    }

    pub(super) fn frame_value(
        &mut self,
        record: &[u8],
        canonical: bool,
    ) -> Result<Value, StoreError> {
        let value = decode_value_for_profile(record, self.profile)?;
        if canonical {
            continuation::check_canonical_frame_encoding(&value, record)?;
        }
        self.enroll_frame_value(&value);
        Ok(value)
    }

    fn enroll_frame_value(&mut self, value: &Value) {
        if matches!(
            value,
            Value::Object(_) | Value::DynamicSymbol(_) | Value::Native(_)
        ) {
            self.pending.extend(Reference::from_value(value.clone()));
        }
    }

    fn frame_values(
        &mut self,
        id: SuspensionId,
        layout: FrameLayout,
        site: &AwaitSite,
        step: bool,
    ) -> Result<FrameValues, StoreError> {
        let strings: BTreeSet<_> = site.string_operands.iter().copied().collect();
        let patterns: BTreeMap<_, _> = site.operand_kinds.iter().copied().collect();
        let mut expressions = BTreeMap::<_, Vec<_>>::new();
        for &(position, kind) in &site.expression_operands {
            expressions.entry(position).or_default().push(kind);
        }
        let first_saved = 2 + layout.operand_count;
        let mut objects = Vec::new();
        let mut saved = Vec::new();
        let canonical = matches!(id, SuspensionId::AsyncGenerator(_));
        for slot in 1..first_saved + layout.saved_completion_count {
            let optional = slot == 1 || slot >= first_saved;
            let record = self.require(
                &continuation::value_key(id, slot),
                MAX_VALUE_BYTES + usize::from(optional),
            )?;
            if optional {
                let value = continuation::optional_frame_payload(&record)?;
                if slot == 1
                    && (step && value.is_none()
                        || (site.requires_empty_completion
                            || layout.offset & continuation::ASYNC_CLOSE_BIT != 0)
                            && value.is_some())
                {
                    return Err(corrupt("unexpected weak continuation completion"));
                }
                if slot >= first_saved {
                    saved.push(value.is_some());
                }
                if let Some(value) = value {
                    self.frame_value(value, canonical)?;
                }
            } else {
                let value = self.frame_value(&record, canonical)?;
                let position = (slot - 2) as usize;
                if strings.contains(&position) && !matches!(value, Value::String(_)) {
                    return Err(corrupt("invalid weak continuation string operand"));
                }
                if let Some(kind) = patterns.get(&position) {
                    let valid = match kind {
                        PatternOperandKind::CheckedSource => {
                            !matches!(value, Value::Undefined | Value::Null)
                        }
                        PatternOperandKind::PropertyKey => matches!(
                            value,
                            Value::String(_) | Value::Symbol(_) | Value::DynamicSymbol(_)
                        ),
                    };
                    if !valid {
                        return Err(corrupt("invalid weak continuation pattern operand"));
                    }
                }
                if let Some(kinds) = expressions.get(&position) {
                    for &kind in kinds {
                        continuation::check_expression_operand(kind, &value)?;
                    }
                }
                // Only literal builders need to match a retained operand identity.
                objects.push(match value {
                    Value::Object(id) => Some(id),
                    _ => None,
                });
            }
        }
        Ok(FrameValues { objects, saved })
    }

    pub(super) fn frame_iterator(
        &mut self,
        body: &[u8],
        offset: u32,
        async_loop: bool,
        canonical: bool,
    ) -> Result<(), StoreError> {
        let split = continuation::open_iterator_next_start(body, offset, async_loop)?;
        let canonical = canonical || async_loop;
        let iterator = self.frame_value(&body[FOR_OF_PREFIX_BYTES..split], canonical)?;
        if !matches!(iterator, Value::Object(_) | Value::Native(_)) {
            return Err(corrupt("invalid weak continuation iterator object"));
        }
        self.frame_value(&body[split..], canonical)?;
        Ok(())
    }

    fn frame_enumeration(
        &mut self,
        id: SuspensionId,
        slot: u32,
        offset: u32,
    ) -> Result<usize, StoreError> {
        let raw = self.require(&continuation::for_in_key(id, slot), 12)?;
        let link = continuation::SuspendedForIn::decode(&raw)?;
        if link.acquire_offset != offset
            || link.enumeration > self.frontier(&for_in::allocation_key())?
        {
            return Err(corrupt("invalid weak continuation enumeration link"));
        }
        let key = for_in::execution_key(for_in::CURSOR, link.enumeration, &[]);
        let record = self.require(&key, for_in::MAX_CURSOR_BYTES)?;
        let (cursor, owner) = ForInCursor::decode(link.enumeration, &record, self.profile)?;
        let expected = match id {
            SuspensionId::Async(frame) => ForInOwner::Suspended(frame, slot),
            SuspensionId::Generator(frame) => ForInOwner::Generator(frame, slot),
            SuspensionId::AsyncGenerator(frame) => ForInOwner::AsyncGenerator(frame, slot),
        };
        if owner != expected || cursor.acquire_offset != offset {
            return Err(corrupt("invalid weak continuation enumeration owner"));
        }
        let mut bytes = cursor.snapshot_bytes as usize;
        let mut names = BTreeSet::new();
        for index in 0..cursor.snapshot_count {
            let record = self.require(
                &cursor.snapshot_key(index),
                bytes.min(for_in::MAX_NAME_BYTES),
            )?;
            for_in::legal_name(&record)?;
            bytes -= record.len();
            if !names.insert(record) {
                return Err(corrupt(
                    "duplicate weak continuation enumeration snapshot key",
                ));
            }
        }
        if bytes != 0 {
            return Err(corrupt(
                "weak continuation enumeration snapshot byte mismatch",
            ));
        }
        bytes = cursor.visited_bytes as usize;
        for index in 0..cursor.visited_count {
            let record =
                self.require(&cursor.visit_key(index), bytes.min(for_in::MAX_NAME_BYTES))?;
            for_in::legal_name(&record)?;
            bytes -= record.len();
            if self.require(&cursor.seen_key(&record), 4)? != index.to_be_bytes() {
                return Err(corrupt(
                    "invalid weak continuation enumeration seen backlink",
                ));
            }
        }
        if bytes != 0 {
            return Err(corrupt(
                "weak continuation enumeration visited byte mismatch",
            ));
        }
        let width = cursor.name_bytes();
        self.pending.extend(Reference::from_value(cursor.object));
        Ok(width)
    }

    fn frame_builders(
        &mut self,
        id: SuspensionId,
        layout: FrameLayout,
        site: &AwaitSite,
        objects: &[Option<ObjectId>],
        scopes: &[Option<ObjectId>],
        scope_prefix: usize,
    ) -> Result<(), StoreError> {
        for (slot, role) in (0..).zip(&site.active_object_literals) {
            let record = self.require(&continuation::object_literal_key(id, slot), 16)?;
            let literal = continuation::SuspendedObjectLiteral::decode(&record)?;
            let owner = id.literal_owner(slot);
            if literal.begin_offset != role.byte_offset
                || literal.operand as usize != role.operand
                || objects.get(role.operand) != Some(&Some(literal.target))
                || self.require(
                    &continuation::object_literal_owner_key(literal.target),
                    owner.len(),
                )? != owner
                || !matches!(self.header(literal.target)?, Object::Ordinary)
                || (self.length)(&object_key(literal.target, property::EXTENSIBILITY_PREFIX))?
                    .is_some()
            {
                return Err(corrupt(
                    "invalid weak continuation object literal owner or target",
                ));
            }
        }
        let mut totals = (0, 0);
        for (slot, role) in (0..).zip(&site.active_spreads) {
            let header = self.frame_spread(id, slot, role)?;
            totals.0 += header.entries;
            totals.1 += header.bytes;
            if totals.0 > spread::MAX_SPREAD_TOTAL_ENTRIES
                || totals.1 > spread::MAX_SPREAD_TOTAL_BYTES
            {
                return Err(corrupt("weak continuation spread budget exceeded"));
            }
        }
        for (slot, role) in (0..).zip(&site.active_classes) {
            self.frame_class(id, slot, role, layout, scopes, scope_prefix)?;
        }
        Ok(())
    }

    fn frame_spread(
        &mut self,
        id: SuspensionId,
        slot: u32,
        role: &ActiveSpread,
    ) -> Result<SpreadHeader, StoreError> {
        let record = self.require(&continuation::spread_key(id, slot), 12)?;
        let link = continuation::SuspendedSpread::decode(&record)?;
        if link.begin_offset != role.byte_offset
            || link.builder > self.frontier(&spread::counter_key())?
        {
            return Err(corrupt("invalid weak continuation spread link"));
        }
        let builder = link.builder;
        let key = spread::spread_key(spread::SPREAD_BUILDER_PREFIX, builder, None);
        let record = self.require(&key, spread::SPREAD_HEADER_BYTES)?;
        let header = SpreadHeader::decode(&record)?;
        let frame = id.word();
        let owner = match id {
            SuspensionId::Async(_) => SpreadOwner::Suspended { frame, slot },
            SuspensionId::Generator(_) => SpreadOwner::Generator { frame, slot },
            SuspensionId::AsyncGenerator(_) => SpreadOwner::AsyncGenerator { frame, slot },
        };
        if header.owner != owner || header.begin != role.byte_offset || header.kind != role.kind {
            return Err(corrupt("invalid weak continuation spread owner or kind"));
        }
        let mut remaining = header.bytes as usize;
        for (prefix, expected) in [
            (
                spread::SPREAD_CALLEE_PREFIX,
                matches!(role.kind, SpreadKind::Call | SpreadKind::Construct),
            ),
            (
                spread::SPREAD_RECEIVER_PREFIX,
                role.kind == SpreadKind::Call,
            ),
        ] {
            let key = spread::spread_key(prefix, builder, None);
            if expected {
                let raw = self.require(&key, remaining.min(MAX_VALUE_BYTES))?;
                remaining -= raw.len();
                self.pending
                    .extend(Reference::from_value(spread::decode_spread_value(
                        &raw,
                        self.profile,
                    )?));
            } else if (self.length)(&key)?.is_some() {
                return Err(corrupt("unexpected weak continuation spread capture"));
            }
        }
        let mut previous = None;
        for index in 0..header.entries {
            let key = spread::spread_key(spread::SPREAD_ENTRY_PREFIX, builder, Some(index));
            let record = self.require(&key, 4 + remaining.min(MAX_VALUE_BYTES))?;
            let (logical, value) = record
                .split_at_checked(4)
                .ok_or_else(|| corrupt("short weak continuation spread entry"))?;
            let logical = u32::from_be_bytes(logical.try_into().unwrap());
            if logical >= header.next
                || previous.is_some_and(|prior| prior >= logical)
                || (header.kind != SpreadKind::Array && logical != index)
            {
                return Err(corrupt("invalid weak continuation spread entry order"));
            }
            previous = Some(logical);
            remaining -= value.len();
            self.pending
                .extend(Reference::from_value(spread::decode_spread_value(
                    value,
                    self.profile,
                )?));
        }
        if remaining != 0 {
            return Err(corrupt("weak continuation spread byte mismatch"));
        }
        Ok(header)
    }

    fn frame_class(
        &mut self,
        id: SuspensionId,
        slot: u32,
        role: &ActiveClass,
        layout: FrameLayout,
        scopes: &[Option<ObjectId>],
        scope_prefix: usize,
    ) -> Result<(), StoreError> {
        let owner = ClassBuilderOwner {
            kind: match id {
                SuspensionId::Async(_) => 0,
                SuspensionId::Generator(_) => 1,
                SuspensionId::AsyncGenerator(_) => 2,
            },
            id: id.word(),
            slot,
        };
        let captures = scopes
            .get(..scope_prefix + role.scope_depth)
            .ok_or_else(|| corrupt("missing weak continuation class scopes"))?;
        let scope = captures.last().copied().flatten();
        let program = self.program(layout.artifact)?;
        if role.preformation {
            let record =
                self.require(&derived::derived_heritage_key(owner), SavedHeritage::WIDTH)?;
            let saved = SavedHeritage::decode(&record)?;
            let reverse = self.require(
                &derived::derived_heritage_owner_key(saved.scope),
                ClassBuilderOwner::WIDTH,
            )?;
            if ClassBuilderOwner::decode(&reverse)? != owner
                || saved.opener != role.byte_offset
                || role.next_member != 0
                || scope != Some(saved.scope)
                || !matches!(self.header(saved.scope)?, Object::Ordinary)
            {
                return Err(corrupt("invalid weak continuation class heritage owner"));
            }
            let Some((_, Op::DerivedClassBegin { binding, .. })) =
                program.class_site_at_offset(layout.function, role.byte_offset)
            else {
                return Err(corrupt("invalid weak continuation class heritage site"));
            };
            if let Some(name) = binding {
                let cell = self.require(&scoped_key(saved.scope, name), 1)?;
                if cell != [0] {
                    return Err(corrupt("invalid weak continuation class heritage binding"));
                }
            }
        } else {
            let record = self.require(
                &class_builder_key(owner.kind, owner.id, slot),
                ClassBuilder::WIDTH,
            )?;
            let stored = ClassBuilder::decode(&record)?;
            let reverse = self.require(
                &class_builder_owner_key(stored.constructor),
                ClassBuilderOwner::WIDTH,
            )?;
            let record = self.require(
                &class_constructor_key(stored.constructor),
                ClassConstructor::WIDTH,
            )?;
            let constructor = ClassConstructor::decode(&record)?;
            let closure = Closure::decode(
                &self.require(&closure_key(stored.constructor), MAX_CLOSURE_BYTES)?,
            )?;
            if ClassBuilderOwner::decode(&reverse)? != owner
                || stored.opener != role.byte_offset
                || stored.next_member as usize != role.next_member
                || constructor.lifecycle != ClassLifecycle::Building
                || constructor.opener != stored.opener
                || constructor.function != layout.function
                || closure.code != layout.artifact
                || closure.compartment != layout.home.0
                || closure.global != layout.global
                || !closure
                    .scopes
                    .iter()
                    .copied()
                    .eq(captures.iter().flatten().copied())
                || scope != Some(constructor.scope)
                || !matches!(
                    self.header(stored.constructor)?,
                    Object::ConstructibleClosure
                )
                || !matches!(self.header(constructor.prototype)?, Object::Ordinary)
            {
                return Err(corrupt("invalid weak continuation class builder owner"));
            }
            let plan = program
                .class_element_plan(layout.function, role.opener)
                .ok_or_else(|| corrupt("missing weak continuation class plan"))?;
            let keys = plan
                .computed_prefix(role.next_member)
                .ok_or_else(|| corrupt("invalid weak continuation class progress"))?;
            for &site in keys {
                let offset = program
                    .class_site_offset(layout.function as usize, site)
                    .ok_or_else(|| {
                        corrupt("invalid weak continuation computed class field site")
                    })?;
                let raw = self.require(
                    &class_field_key(stored.constructor, offset),
                    MAX_CLASS_FIELD_KEY_BYTES,
                )?;
                self.pending
                    .extend(Reference::from_value(decode_class_field_key(
                        &raw,
                        self.profile,
                    )?));
            }
            self.pending.push(Reference::Object(stored.constructor));
            self.pending.push(Reference::Object(constructor.prototype));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "frame_slots_tests.rs"]
mod tests;
