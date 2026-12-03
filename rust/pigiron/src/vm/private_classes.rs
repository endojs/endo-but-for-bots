//! Lexically indexed private class authority and receiver attachments.

use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

use pigiron_promise_jobs::ContinuationId;

use crate::{
    compiler::{Op, PrivateDeclaration, PrivateOwner, ScriptProgram, UpdateMode},
    heap::{
        classes::{
            class_builder_key, class_builder_owner_key, class_member_key, ClassBuilder,
            ClassBuilderOwner, ClassConstructor, ClassLifecycle, ClassMember,
        },
        continuation::{FrameLayout, SuspensionId},
        encoded_value_width,
        private_classes::{
            private_class_method_key, private_class_scope_key, private_element_key,
            PrivateClassScope, PrivateElement, MAX_PRIVATE_ELEMENT_BYTES,
        },
        GeneratorStatus, Native,
    },
    store::{Change, PointKey},
};

use super::{
    classes::{ClassSlot, LiveClass},
    closures::{arrow_this_key, Closure},
    invalid_code, read_point, ObjectId, Stop, StoreGroup, Value, Vm, VmResult, MAX_CALL_DEPTH,
};

pub(super) struct LivePrivateOwner {
    constructor: ObjectId,
    companion: ClassConstructor,
    // The weak link selects the exact activation slot, including in a caller.
    slot: Weak<Cell<LiveClass>>,
}

pub(super) struct SelectedPrivateMethod {
    pub(super) id: ObjectId,
    pub(super) closure: Closure,
    pub(super) home: ObjectId,
    pub(super) owner_scope: ObjectId,
}

enum CaptureSource<'a> {
    Closure(&'a [ObjectId]),
    Frame(u32, crate::compiler::PrivateUse),
}

pub(super) struct PrivateSelection<'a> {
    owner: PrivateOwner,
    constructor: ObjectId,
    companion: ClassConstructor,
    closure: Closure,
    declaration: &'a PrivateDeclaration,
    key: PointKey,
    receiver_is_constructor: bool,
}

impl<G: StoreGroup> Vm<'_, G> {
    fn register_private_owner(&mut self, slot: &ClassSlot) -> VmResult<()> {
        self.charge(1)?;
        let mut live = slot.get();
        let (constructor, companion) = live
            .formed
            .ok_or_else(|| invalid_code("unformed private class owner"))?;
        let limit = (MAX_CALL_DEPTH as usize)
            .checked_mul(256)
            .ok_or_else(|| invalid_code("live private owner bound overflow"))?;
        if self.private_live_owners.len() >= limit {
            return Err(Stop::Resource("private-regions"));
        }
        live.has_private_scope = true;
        slot.set(live);
        if self
            .private_live_owners
            .insert(
                live.scope,
                LivePrivateOwner {
                    constructor,
                    companion,
                    slot: Rc::downgrade(slot),
                },
            )
            .is_some()
        {
            return Err(invalid_code("duplicate live private owner"));
        }
        Ok(())
    }

    pub(super) fn release_private_owner(&mut self, class: LiveClass) -> VmResult<()> {
        if class.has_private_scope {
            self.charge(1)?;
            if self.private_live_owners.remove(&class.scope).is_none() {
                return Err(invalid_code("missing live private class owner on release"));
            }
        }
        Ok(())
    }

    pub(super) fn form_private_scope(
        &mut self,
        program: &ScriptProgram,
        slot: &ClassSlot,
        constructor: ObjectId,
        companion: ClassConstructor,
    ) -> VmResult<()> {
        if !self.profile.supports_private_class_elements()
            || Self::instance_field_plan(program, companion)?
                .private_declarations
                .is_empty()
        {
            return Ok(());
        }
        self.write_private_scope(companion.scope, constructor, PrivateClassScope::ACTIVE)?;
        self.register_private_owner(slot)
    }

    fn write_private_scope(
        &mut self,
        scope: ObjectId,
        constructor: ObjectId,
        abandonment: u32,
    ) -> VmResult<()> {
        self.charge(1)?;
        self.heap.group().stage(
            &[Change::Put(
                private_class_scope_key(scope),
                PrivateClassScope {
                    constructor,
                    abandonment,
                }
                .encode(),
            )],
            &[],
        )?;
        Ok(())
    }

    pub(super) fn abandon_private_scope(&mut self, class: LiveClass) -> VmResult<()> {
        if class.has_private_scope {
            let (constructor, _) = class
                .formed
                .ok_or_else(|| invalid_code("unformed abandoned private class"))?;
            let abandonment = u32::try_from(class.layout.next_member)
                .map_err(|_| invalid_code("invalid private abandonment ordinal"))?;
            self.write_private_scope(class.scope, constructor, abandonment)?;
            self.release_private_owner(class)?;
        }
        Ok(())
    }

    pub(super) fn read_private_scope(&mut self, scope: ObjectId) -> VmResult<PrivateClassScope> {
        self.charge(1)?;
        let bytes = read_point(
            self.heap.group(),
            private_class_scope_key(scope),
            PrivateClassScope::WIDTH,
        )?
        .ok_or_else(|| invalid_code("missing private class scope authority"))?;
        Ok(PrivateClassScope::decode(&bytes)?)
    }

    pub(super) fn restore_private_scope(
        &mut self,
        slot: &ClassSlot,
        program: &ScriptProgram,
    ) -> VmResult<()> {
        if !self.profile.supports_private_class_elements() {
            return Ok(());
        }
        let live = slot.get();
        let (constructor, companion) = live
            .formed
            .ok_or_else(|| invalid_code("unformed restored private scope"))?;
        if Self::instance_field_plan(program, companion)?
            .private_declarations
            .is_empty()
        {
            return Ok(());
        }
        let scope = self.read_private_scope(live.scope)?;
        if scope.constructor != constructor || scope.abandonment != PrivateClassScope::ACTIVE {
            return Err(invalid_code(
                "restored private scope disagrees with builder",
            ));
        }
        self.charge(1)?;
        let closure = self.read_closure(constructor)?;
        self.validate_private_method_prefix(
            program,
            companion,
            constructor,
            &closure,
            live.layout.next_member,
        )?;
        self.register_private_owner(slot)
    }

    pub(super) fn write_private_method(
        &mut self,
        scope: ObjectId,
        offset: u32,
        method: ObjectId,
    ) -> VmResult<()> {
        self.charge(1)?;
        self.heap.group().stage(
            &[Change::Put(
                private_class_method_key(scope, offset),
                method.to_bytes().to_vec(),
            )],
            &[],
        )?;
        Ok(())
    }

    pub(super) fn validate_private_method_link(
        &mut self,
        member: ClassMember,
        companion: ClassConstructor,
        method: ObjectId,
    ) -> VmResult<()> {
        let authority = self.read_private_scope(companion.scope)?;
        let recorded_abandonment = authority.abandonment != PrivateClassScope::ACTIVE;
        if authority.constructor != member.constructor
            || recorded_abandonment != (companion.lifecycle == ClassLifecycle::Abandoned)
            || self.read_private_method(companion.scope, member.offset)? != method
        {
            return Err(invalid_code(
                "private method lacks its same-site plan authority",
            ));
        }
        Ok(())
    }

    pub(super) fn read_private_method(
        &mut self,
        scope: ObjectId,
        offset: u32,
    ) -> VmResult<ObjectId> {
        self.charge(1)?;
        let bytes = read_point(
            self.heap.group(),
            private_class_method_key(scope, offset),
            8,
        )?
        .ok_or_else(|| invalid_code("missing private class method plan point"))?;
        Ok(ObjectId::read(&bytes)?)
    }

    pub(super) fn validate_private_method_prefix(
        &mut self,
        program: &ScriptProgram,
        companion: ClassConstructor,
        constructor: ObjectId,
        closure: &Closure,
        next_member: usize,
    ) -> VmResult<()> {
        let plan = Self::instance_field_plan(program, companion)?;
        let sites = plan
            .private_method_prefix(next_member)
            .ok_or_else(|| invalid_code("invalid private method discovery prefix"))?;
        for &site in sites {
            self.select_private_method(
                program,
                companion.function,
                site,
                constructor,
                companion,
                closure,
            )?;
        }
        Ok(())
    }

    fn select_private_method(
        &mut self,
        program: &ScriptProgram,
        entry: u32,
        site: usize,
        constructor: ObjectId,
        companion: ClassConstructor,
        closure: &Closure,
    ) -> VmResult<SelectedPrivateMethod> {
        let offset = program
            .class_site_offset(entry as usize, site)
            .ok_or_else(|| invalid_code("missing indexed private method site"))?;
        let id = self.read_private_method(companion.scope, offset)?;
        self.check_class_point_owner(id)?;
        self.charge(1)?;
        if id <= constructor || !self.heap.is_method_function(id)? {
            return Err(invalid_code("invalid private method allocation or kind"));
        }
        self.charge(1)?;
        let half = self.read_closure(id)?;
        self.charge(1)?;
        let member = ClassMember::decode(
            &read_point(self.heap.group(), class_member_key(id), ClassMember::WIDTH)?
                .ok_or_else(|| invalid_code("missing private method member companion"))?,
        )?;
        if member
            != (ClassMember {
                constructor,
                offset,
            })
        {
            return Err(invalid_code("private method plan and companion disagree"));
        }
        let home =
            self.validate_class_member_site(id, &half, program, member, companion, closure)?;
        Ok(SelectedPrivateMethod {
            id,
            closure: half,
            home,
            owner_scope: companion.scope,
        })
    }

    fn validate_private_owner(
        &mut self,
        program: &ScriptProgram,
        owner: PrivateOwner,
        compartment: u64,
        global: ObjectId,
        source: CaptureSource<'_>,
        scope: ObjectId,
    ) -> VmResult<(ObjectId, ClassConstructor, Closure)> {
        let authority = self.read_private_scope(scope)?;
        self.check_class_point_owner(authority.constructor)?;
        self.charge(1)?;
        let closure = self.read_closure(authority.constructor)?;
        let (companion, _) =
            self.validate_class_constructor(authority.constructor, &closure, program, None)?;
        let opener = program.class_site_offset(owner.entry as usize, owner.opener);
        if companion.scope != scope
            || companion.function != owner.entry
            || Some(companion.opener) != opener
            || closure.compartment != compartment
            || closure.global != global
        {
            return Err(invalid_code("invalid private lexical owner"));
        }
        match source {
            CaptureSource::Closure(scopes) => {
                self.compare_class_captures(&closure.scopes, scopes.iter().copied())?;
            }
            CaptureSource::Frame(entry, site) => {
                if closure.scopes.len() != site.capture + 1 {
                    return Err(invalid_code("private owner capture count mismatch"));
                }
                let mut slots = program.private_frame_scope_slots(entry, site);
                for expected in closure.scopes.iter().rev() {
                    self.charge(1)?;
                    let actual = slots
                        .next()
                        .and_then(|slot| self.frame.scopes.get(slot))
                        .copied()
                        .flatten();
                    if actual != Some(*expected) {
                        return Err(invalid_code("private owner frame capture mismatch"));
                    }
                }
                if slots.next().is_some() {
                    return Err(invalid_code("excess private owner frame capture"));
                }
            }
        }
        if matches!(
            program.class_site_at_offset(companion.function, companion.opener),
            Some((_, Op::ClassBegin { .. }))
        ) {
            self.validate_derived_closure_grant(closure.compartment, program)?;
        }
        let plan = Self::instance_field_plan(program, companion)?;
        if plan.private_declarations.is_empty() {
            return Err(invalid_code("private authority for empty class plan"));
        }
        match companion.lifecycle {
            ClassLifecycle::Building if authority.abandonment == PrivateClassScope::ACTIVE => {
                self.validate_private_builder(program, authority.constructor, companion, &closure)?;
            }
            ClassLifecycle::Complete if authority.abandonment == PrivateClassScope::ACTIVE => {}
            ClassLifecycle::Abandoned
                if authority.abandonment != PrivateClassScope::ACTIVE
                    && plan
                        .private_method_prefix(authority.abandonment as usize)
                        .is_some() => {}
            _ => return Err(invalid_code("invalid private class abandonment ordinal")),
        }
        if companion.lifecycle != ClassLifecycle::Building {
            self.charge(1)?;
            if read_point(
                self.heap.group(),
                class_builder_owner_key(authority.constructor),
                ClassBuilderOwner::WIDTH,
            )?
            .is_some()
            {
                return Err(invalid_code(
                    "inactive private class has saved builder owner",
                ));
            }
        }
        Ok((authority.constructor, companion, closure))
    }

    fn validate_private_builder(
        &mut self,
        program: &ScriptProgram,
        constructor: ObjectId,
        companion: ClassConstructor,
        closure: &Closure,
    ) -> VmResult<()> {
        self.charge(1)?;
        let live = self.private_live_owners.get(&companion.scope);
        if let Some(owner) = live {
            let slot = owner
                .slot
                .upgrade()
                .ok_or_else(|| invalid_code("stale live private owner"))?;
            let slot = slot.get();
            if owner.constructor != constructor
                || owner.companion != companion
                || slot.formed != Some((constructor, companion))
                || slot.scope != companion.scope
                || !slot.has_private_scope
                || slot.layout.preformation
                || slot.layout.byte_offset != companion.opener
                || Self::instance_field_plan(program, companion)?
                    .private_method_prefix(slot.layout.next_member)
                    .is_none()
            {
                return Err(invalid_code("invalid live private builder slot"));
            }
            return Ok(());
        }
        self.charge(1)?;
        let bytes = read_point(
            self.heap.group(),
            class_builder_owner_key(constructor),
            ClassBuilderOwner::WIDTH,
        )?
        .ok_or_else(|| invalid_code("missing saved private builder owner"))?;
        let owner = ClassBuilderOwner::decode(&bytes)?;
        self.charge(1)?;
        let bytes = read_point(
            self.heap.group(),
            class_builder_key(owner.kind, owner.id, owner.slot),
            ClassBuilder::WIDTH,
        )?
        .ok_or_else(|| invalid_code("missing selected saved private builder slot"))?;
        let builder = ClassBuilder::decode(&bytes)?;
        let (id, header, site): (_, FrameLayout, _) = if owner.kind == 0 {
            let id = ContinuationId(owner.id);
            self.charge(1)?;
            let header = self.heap.continuation_header(id)?;
            let site = program
                .await_site_at_offset(header.function as usize, header.await_offset)
                .ok_or_else(|| invalid_code("invalid private builder await site"))?;
            (SuspensionId::Async(id), header.into(), site)
        } else if owner.kind == 2 {
            if !self.profile.supports_async_generators() {
                return Err(invalid_code(
                    "private builder requires async generator profile",
                ));
            }
            let id = ContinuationId(owner.id);
            let frame = self
                .asyncgen_frame_header(id)?
                .ok_or_else(|| invalid_code("missing private builder async generator frame"))?;
            self.check_class_point_owner(frame.generator)?;
            let generator = self.asyncgen_header(frame.generator)?;
            generator.validate_committed()?;
            if generator.activation != id
                || generator.home != frame.layout.home
                || !self.heap.is_async_generator(frame.generator)?
                || self.heap.has_continuation_frame(id)?
                || !matches!(
                    generator.state,
                    crate::heap::async_generators::State::SuspendedYield
                        | crate::heap::async_generators::State::Executing
                )
                || (generator.state == crate::heap::async_generators::State::Executing
                    && generator.head != frame.head)
            {
                return Err(invalid_code(
                    "invalid private builder async generator owner",
                ));
            }
            let (site, _) = self.asyncgen_frame_site(id, frame, program)?;
            let header = frame
                .layout
                .layout(site.operand_count, site.saved_completion_count)?;
            (SuspensionId::AsyncGenerator(id), header, site)
        } else {
            let id = ObjectId::read(&owner.id.to_be_bytes())?;
            self.check_class_point_owner(id)?;
            self.charge(1)?;
            if self.heap.generator_status(id)? != Some(GeneratorStatus::Yield) {
                return Err(invalid_code("private builder generator is not suspended"));
            }
            self.charge(1)?;
            let header = self.heap.generator_header(id)?;
            let site = program
                .generator_site_at_offset(header.function as usize, header.offset)
                .ok_or_else(|| invalid_code("invalid private builder yield site"))?;
            let header = header.layout(site.operand_count, site.saved_completion_count)?;
            (SuspensionId::Generator(id), header, site)
        };
        let slot = site
            .active_classes
            .get(owner.slot as usize)
            .ok_or_else(|| invalid_code("missing verifier-selected private builder"))?;
        if header.artifact != closure.code
            || header.function != companion.function
            || header.home.0 != closure.compartment
            || header.global != closure.global
            || header.class_count != Some(site.active_classes.len() as u32)
            || slot.preformation
            || slot.byte_offset != companion.opener
            || builder.constructor != constructor
            || builder.opener != companion.opener
            || builder.next_member as usize != slot.next_member
        {
            return Err(invalid_code("saved private builder authority mismatch"));
        }
        self.check_class_point_owner(header.callee)?;
        self.charge(1)?;
        let callee = self.read_closure(header.callee)?;
        let scope_prefix = callee.scopes.len() + 1;
        let function = header
            .function
            .checked_sub(1)
            .and_then(|entry| program.functions().get(entry as usize))
            .ok_or_else(|| invalid_code("invalid private builder function"))?;
        if callee.code != header.artifact
            || callee.function != header.function
            || callee.compartment != header.home.0
            || callee.global != header.global
            || program.private_capture_count(callee.function) != Some(callee.scopes.len())
            || function.is_generator != id.is_generator()
            || function.is_async == matches!(id, SuspensionId::Generator(_))
            || header.scope_count as usize != scope_prefix + site.scope_entries.len()
        {
            return Err(invalid_code("saved private builder callee mismatch"));
        }
        let fuel = &mut self.fuel;
        self.heap.validate_saved_private_callee(
            header.callee,
            function.method.is_some(),
            || Self::debit(fuel, 1),
        )?;
        if !function.is_arrow {
            self.charge(1)?;
            if read_point(self.heap.group(), arrow_this_key(header.callee), 0)?.is_some() {
                return Err(invalid_code("non-arrow saved callee has an arrow receiver"));
            }
        }
        let mut scopes = Vec::with_capacity(closure.scopes.len());
        let end = scope_prefix + slot.scope_depth;
        if end > header.scope_count as usize {
            return Err(invalid_code(
                "saved private builder scope position out of bounds",
            ));
        }
        for index in 0..end {
            self.charge(1)?;
            let scope = self.heap.continuation_scope(id, index as u32)?;
            if let Some(&captured) = callee.scopes.get(index) {
                if scope != Some(captured) {
                    return Err(invalid_code(
                        "saved private builder captured scope mismatch",
                    ));
                }
            } else {
                let expected = if index == scope_prefix - 1 {
                    true
                } else {
                    let entry = site.scope_entries[index - scope_prefix];
                    match function.ops.get(entry) {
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
                                .is_some_and(|layout| layout.contains_expression) =>
                        {
                            true
                        }
                        _ => return Err(invalid_code("invalid saved private scope entry")),
                    }
                };
                if scope.is_some() != expected {
                    return Err(invalid_code(
                        "saved private builder scope occupancy mismatch",
                    ));
                }
            }
            if let Some(scope) = scope {
                scopes.push(scope);
            }
        }
        if scopes.last() != Some(&companion.scope) {
            return Err(invalid_code("saved private builder lacks its scope slot"));
        }
        self.compare_class_captures(&closure.scopes, scopes.into_iter())?;
        self.validate_private_method_prefix(
            program,
            companion,
            constructor,
            closure,
            slot.next_member,
        )
    }

    pub(super) fn validate_private_captures(
        &mut self,
        closure: &Closure,
        program: &ScriptProgram,
    ) -> VmResult<()> {
        self.validate_private_captures_except(closure, program, None)
    }

    pub(super) fn validate_private_captures_except(
        &mut self,
        closure: &Closure,
        program: &ScriptProgram,
        authenticated_scope: Option<ObjectId>,
    ) -> VmResult<()> {
        if !self.profile.supports_private_class_elements() {
            return Ok(());
        }
        if program.private_capture_count(closure.function) != Some(closure.scopes.len()) {
            return Err(invalid_code("invalid private capture projection length"));
        }
        for capture in program.private_captures(closure.function) {
            if authenticated_scope == closure.scopes.get(capture.position).copied()
                && authenticated_scope.is_some()
            {
                continue;
            }
            self.charge(1)?;
            let scopes = closure
                .scopes
                .get(..=capture.position)
                .ok_or_else(|| invalid_code("missing required private closure capture"))?;
            self.validate_private_owner(
                program,
                capture.owner,
                closure.compartment,
                closure.global,
                CaptureSource::Closure(scopes),
                scopes[capture.position],
            )?;
        }
        Ok(())
    }

    pub(super) fn authenticate_private_value(&mut self, value: &Value) -> VmResult<()> {
        match value {
            Value::Object(id) => {
                self.check_class_point_owner(*id)?;
                self.check_derived_object_reference(value)
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.check_class_point_owner(*identity)?;
                let fuel = &mut self.fuel;
                self.heap
                    .promise_endowment_home_with(*identity, *tag, || Self::debit(fuel, 1))?;
                Ok(())
            }
            Value::Native(_) | Value::Symbol(_) => {
                // The same typed Value decoder enforces the pinned manifest on reads.
                self.check_value_reference(value)
            }
            Value::DynamicSymbol(id) => self.validate_dynamic_symbol(*id).map(|_| ()),
            _ => Ok(()),
        }
    }

    pub(super) fn select_private<'a>(
        &mut self,
        program: &'a ScriptProgram,
        entry: usize,
        site: usize,
        receiver: &Value,
    ) -> VmResult<PrivateSelection<'a>> {
        self.charge(1)?;
        let use_site = program
            .private_use(entry as u32, site)
            .ok_or_else(|| invalid_code("missing verified private access site"))?;
        let scope = self
            .frame
            .scopes
            .get(use_site.frame_slot)
            .copied()
            .flatten()
            .ok_or_else(|| invalid_code("missing private access scope"))?;
        let (constructor, companion, closure) = self.validate_private_owner(
            program,
            use_site.owner,
            self.frame.compartment,
            self.frame.global,
            CaptureSource::Frame(entry as u32, use_site),
            scope,
        )?;
        if !matches!(receiver, Value::Object(_) | Value::Native(_)) {
            return Err(Stop::TYPE_ERROR);
        }
        self.authenticate_private_value(receiver)?;
        let plan = Self::instance_field_plan(program, companion)?;
        let declaration = plan
            .private_declarations
            .get(use_site.ordinal as usize)
            .ok_or_else(|| invalid_code("unknown private declaration ordinal"))?;
        let key = private_element_key(receiver, scope, use_site.ordinal, self.profile)?;
        Ok(PrivateSelection {
            owner: use_site.owner,
            constructor,
            companion,
            closure,
            declaration,
            key,
            receiver_is_constructor: receiver == &Value::Object(constructor),
        })
    }

    fn read_private_element(&mut self, key: &PointKey) -> VmResult<Option<PrivateElement>> {
        self.charge(1)?;
        let Some(bytes) = self.read_bigint_value_point(key, MAX_PRIVATE_ELEMENT_BYTES, 1)? else {
            return Ok(None);
        };
        if bytes.first() == Some(&0) {
            self.charge((bytes.len() - 1) as u64)?;
        }
        let element = PrivateElement::decode(&bytes, self.profile)?;
        if let PrivateElement::Field(value) = &element {
            self.authenticate_private_value(value)?;
        }
        Ok(Some(element))
    }

    fn put_private_element(&mut self, key: PointKey, element: &PrivateElement) -> VmResult<()> {
        self.charge(1)?;
        if let PrivateElement::Field(value) = element {
            let width = encoded_value_width(value);
            if width >= MAX_PRIVATE_ELEMENT_BYTES {
                return Err(Stop::Resource("string-code-units"));
            }
            self.charge(width as u64)?;
            self.meter_bigint_point_write(&key, value, 1)?;
        }
        self.heap
            .group()
            .stage(&[Change::Put(key, element.encode())], &[])?;
        Ok(())
    }

    fn private_element(
        &mut self,
        selection: &PrivateSelection<'_>,
    ) -> VmResult<Option<PrivateElement>> {
        let element = self.read_private_element(&selection.key)?;
        let declaration = selection.declaration;
        let static_valid = !declaration.is_static || selection.receiver_is_constructor;
        let complete = selection.companion.lifecycle == ClassLifecycle::Complete;
        if let Some(element) = &element {
            let right_kind = match element {
                PrivateElement::Field(_) => declaration.field.is_some(),
                PrivateElement::Method => declaration.method.is_some(),
                PrivateElement::Accessor => {
                    declaration.getter.is_some() || declaration.setter.is_some()
                }
            };
            if !complete || !static_valid || !right_kind {
                return Err(invalid_code(
                    "private element disagrees with its declaration",
                ));
            }
        } else if complete && declaration.is_static && static_valid && declaration.field.is_none() {
            return Err(invalid_code(
                "missing mandatory static private method or accessor",
            ));
        }
        Ok(element)
    }

    pub(super) fn private_in(&mut self, selection: &PrivateSelection<'_>) -> VmResult<Value> {
        Ok(Value::Bool(self.private_element(selection)?.is_some()))
    }

    pub(super) fn private_get(
        &mut self,
        program: &ScriptProgram,
        selection: &PrivateSelection<'_>,
        receiver: &Value,
    ) -> VmResult<Value> {
        let (site, accessor) = match self.private_element(selection)? {
            Some(PrivateElement::Field(value)) => return Ok(value),
            Some(PrivateElement::Method) => (selection.declaration.method, false),
            Some(PrivateElement::Accessor) => (selection.declaration.getter, true),
            None => return Err(Stop::TYPE_ERROR),
        };
        let site = site.ok_or(Stop::TYPE_ERROR)?;
        let method = self.select_private_method(
            program,
            selection.owner.entry,
            site,
            selection.constructor,
            selection.companion,
            &selection.closure,
        )?;
        if accessor {
            self.call_selected_private_accessor(program, method, receiver, &[])
        } else {
            Ok(Value::Object(method.id))
        }
    }

    pub(super) fn private_set(
        &mut self,
        program: &ScriptProgram,
        selection: &PrivateSelection<'_>,
        receiver: &Value,
        value: Value,
    ) -> VmResult<()> {
        match self.private_element(selection)? {
            Some(PrivateElement::Field(_)) => {
                self.put_private_element(selection.key.clone(), &PrivateElement::Field(value))
            }
            Some(PrivateElement::Accessor) => {
                let site = selection.declaration.setter.ok_or(Stop::TYPE_ERROR)?;
                let method = self.select_private_method(
                    program,
                    selection.owner.entry,
                    site,
                    selection.constructor,
                    selection.companion,
                    &selection.closure,
                )?;
                self.call_selected_private_accessor(program, method, receiver, &[value])?;
                Ok(())
            }
            Some(PrivateElement::Method) | None => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn private_update(
        &mut self,
        program: &ScriptProgram,
        selection: &PrivateSelection<'_>,
        receiver: &Value,
        mode: UpdateMode,
    ) -> VmResult<Value> {
        let value = self.private_get(program, selection, receiver)?;
        let (next, result) = self.update_values(mode, &value)?;
        self.private_set(program, selection, receiver, next)?;
        Ok(result)
    }

    fn attach_private_element(
        &mut self,
        key: PointKey,
        element: &PrivateElement,
        fresh_static: bool,
    ) -> VmResult<()> {
        if let Some(previous) = self.read_private_element(&key)? {
            if fresh_static || std::mem::discriminant(&previous) != std::mem::discriminant(element)
            {
                return Err(invalid_code(
                    "preexisting private element with invalid lifecycle or kind",
                ));
            }
            return Err(Stop::TYPE_ERROR);
        }
        self.put_private_element(key, element)
    }

    pub(super) fn attach_private_methods(
        &mut self,
        program: &ScriptProgram,
        companion: ClassConstructor,
        receiver: &Value,
        receiver_authenticated: &mut bool,
        is_static: bool,
    ) -> VmResult<()> {
        let plan = Self::instance_field_plan(program, companion)?;
        let ordinals = if is_static {
            &plan.static_private_methods
        } else {
            &plan.instance_private_methods
        };
        if !ordinals.is_empty() {
            self.authenticate_attachment_receiver(receiver, receiver_authenticated)?;
        }
        for &ordinal in ordinals {
            self.charge(1)?;
            let declaration = &plan.private_declarations[ordinal as usize];
            let element = if declaration.method.is_some() {
                PrivateElement::Method
            } else {
                PrivateElement::Accessor
            };
            let key = private_element_key(receiver, companion.scope, ordinal, self.profile)?;
            self.attach_private_element(key, &element, is_static)?;
        }
        Ok(())
    }

    pub(super) fn attach_private_field(
        &mut self,
        companion: ClassConstructor,
        receiver: &Value,
        receiver_authenticated: &mut bool,
        ordinal: u32,
        value: Value,
        is_static: bool,
    ) -> VmResult<()> {
        self.authenticate_attachment_receiver(receiver, receiver_authenticated)?;
        let key = private_element_key(receiver, companion.scope, ordinal, self.profile)?;
        self.attach_private_element(key, &PrivateElement::Field(value), is_static)
    }
    fn authenticate_attachment_receiver(
        &mut self,
        receiver: &Value,
        authenticated: &mut bool,
    ) -> VmResult<()> {
        if !*authenticated {
            self.authenticate_private_value(receiver)?;
            *authenticated = true;
        }
        Ok(())
    }
}
