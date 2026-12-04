//! Validate the indexed slots dictated by a reached closure's verified entry.

use crate::{
    compiler::{ClassRole, Op, ScriptProgram},
    heap::{
        self, arrow_new_target, classes, compartment, derived, method_home, private_classes,
        property::OwnProperty,
    },
    vm::closures::{
        arrow_this_key, closure_key, Closure, ARROW_RECEIVER_PREFIX, MAX_CLOSURE_BYTES,
    },
};

use super::{
    corrupt, decode_value_for_profile, Object, ObjectId, PointKey, Proof, Reference, StoreError,
    Value,
};

pub(super) fn owner(key: &PointKey) -> Option<ObjectId> {
    if let Some(address) = key.key.strip_prefix(classes::CLASS_FIELD_KEY_PREFIX) {
        let (owner, [_, _, _, _]) = address.split_at_checked(8)? else {
            return None;
        };
        return ObjectId::read(owner).ok();
    }
    [
        ARROW_RECEIVER_PREFIX,
        arrow_new_target::ARROW_NEW_TARGET_PREFIX,
        derived::DERIVED_ARROW_PREFIX,
        method_home::METHOD_HOME_PREFIX,
        classes::CLASS_CONSTRUCTOR_PREFIX,
        classes::CLASS_MEMBER_PREFIX,
        classes::CLASS_ELEMENT_ARROW_PREFIX,
    ]
    .into_iter()
    .find_map(|prefix| ObjectId::read(key.key.strip_prefix(prefix)?).ok())
}

impl<'a, R, L> Proof<'a, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    pub(super) fn function_slots(
        &mut self,
        id: ObjectId,
        object: Object,
        closure: &Closure,
    ) -> Result<(), StoreError> {
        let program = self.program(closure.code)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| corrupt("missing verified weak reference closure entry"))?;
        let expected = if function.method.is_some() {
            Object::MethodFunction
        } else if !function.is_async && !function.is_generator && !function.is_arrow {
            Object::ConstructibleClosure
        } else {
            Object::Function
        };
        if std::mem::discriminant(&object) != std::mem::discriminant(&expected)
            || matches!(
                function.class_role,
                Some(ClassRole::FieldInitializer | ClassRole::StaticBlock)
            )
        {
            return Err(corrupt(
                "weak reference closure entry disagrees with object kind",
            ));
        }

        let home_key = method_home::method_home_key(id);
        let needs_home = function.method.is_some()
            || function.inherits_home
            || matches!(
                function.class_role,
                Some(ClassRole::ExplicitConstructor | ClassRole::ExplicitDerivedConstructor)
            );
        let home = if needs_home {
            let home = method_home::decode_method_home(&self.require(&home_key, 8)?)?;
            if home >= id
                || !matches!(
                    self.header(home)?,
                    Object::Ordinary | Object::ConstructibleClosure
                )
            {
                return Err(corrupt("invalid weak reference closure home"));
            }
            if function.class_role.is_none()
                && !function.inherits_home
                && !matches!(self.header(home)?, Object::Ordinary)
            {
                return Err(corrupt("invalid weak reference method home"));
            }
            self.pending.push(Reference::Object(home));
            Some(home)
        } else {
            self.absent_function_slot(&home_key)?;
            None
        };

        let target_key = arrow_new_target::arrow_new_target_key(id);
        let target = if function.captures_new_target {
            let bytes = self.require(&target_key, arrow_new_target::MAX_ARROW_NEW_TARGET_BYTES)?;
            let value = arrow_new_target::decode_arrow_new_target(&bytes, self.profile)?;
            if program.class_arrow_new_target_is_synthetic(closure.function)
                && value != Value::Undefined
            {
                return Err(corrupt("invalid weak reference synthetic new.target"));
            }
            if let Value::Object(target) = value {
                self.check_function_target(target)?;
            }
            self.pending.extend(Reference::from_value(value.clone()));
            Some(value)
        } else {
            self.absent_function_slot(&target_key)?;
            None
        };

        let receiver_key = arrow_this_key(id);
        let receiver = if function.is_arrow && !function.captures_derived_receiver {
            self.arrow_receiver(
                &receiver_key,
                program.class_arrow_home(closure.function).is_some(),
            )?
        } else {
            self.absent_function_slot(&receiver_key)?;
            None
        };

        let derived_key = derived::derived_arrow_key(id);
        if function.captures_derived_receiver {
            let scope = ObjectId::read(&self.require(&derived_key, 8)?)?;
            let site = program
                .derived_arrow_site(closure.function)
                .ok_or_else(|| corrupt("missing weak reference derived arrow entry"))?;
            self.derived_arrow_slot(id, scope, closure, site.constructor, target.as_ref())?;
        } else {
            self.absent_function_slot(&derived_key)?;
        }

        let origin_key = classes::class_element_arrow_key(id);
        if let Some(site) = program.class_arrow_home(closure.function) {
            let constructor = ObjectId::read(&self.require(&origin_key, 8)?)?;
            let (owner, companion) = self.class_owner(id, constructor, closure, &program)?;
            let opener = program.class_site_offset(site.owner as usize, site.opener);
            if companion.lifecycle != classes::ClassLifecycle::Complete
                || companion.function != site.owner
                || Some(companion.opener) != opener
                || !closure.scopes.starts_with(&owner.scopes)
                || if site.is_static {
                    home != Some(constructor) || receiver != Some(Value::Object(constructor))
                } else {
                    home != Some(companion.prototype)
                        || !matches!(receiver, Some(Value::Object(_) | Value::Native(_)))
                }
            {
                return Err(corrupt("invalid weak reference class arrow origin"));
            }
        } else {
            self.absent_function_slot(&origin_key)?;
        }

        let constructor_slot = classes::class_constructor_key(id);
        let member_slot = classes::class_member_key(id);
        match function.class_role {
            Some(
                ClassRole::ExplicitConstructor
                | ClassRole::ExplicitDerivedConstructor
                | ClassRole::DefaultConstructor
                | ClassRole::DefaultDerivedConstructor,
            ) => {
                self.absent_function_slot(&member_slot)?;
                let companion = self.class_constructor_slot(id, closure, &program)?;
                let binding =
                    match program.class_site_at_offset(companion.function, companion.opener) {
                        Some((
                            _,
                            Op::ClassBegin { binding, .. } | Op::DerivedClassBegin { binding, .. },
                        )) => binding,
                        _ => return Err(corrupt("invalid weak reference class constructor site")),
                    };
                if needs_home && home != Some(companion.prototype) {
                    return Err(corrupt("invalid weak reference class constructor home"));
                }
                if let Some(binding) = binding {
                    let key = PointKey {
                        space: crate::store::Space::Execution,
                        key: [
                            b"script-scope/".as_slice(),
                            &companion.scope.to_bytes(),
                            binding.as_bytes(),
                        ]
                        .concat(),
                    };
                    let expected = (companion.lifecycle == classes::ClassLifecycle::Complete)
                        .then_some(Value::Object(id));
                    let bytes = self.require(&key, 10)?;
                    let cell = crate::vm::Cell::decode(&bytes, self.profile)?;
                    if matches!(bytes[0], 1 | 3) || cell.value != expected {
                        return Err(corrupt("invalid weak reference class name binding"));
                    }
                }
                let key = heap::property_key(id, &"prototype".encode_utf16().collect::<Vec<_>>());
                let bytes = self.require(&key, 11)?;
                if !matches!(
                    OwnProperty::decode(&bytes, self.profile)?,
                    OwnProperty::DataDescriptor {
                        value: Value::Object(prototype), writable: false, enumerable: false, configurable: false,
                    } if prototype == companion.prototype
                ) {
                    return Err(corrupt("invalid weak reference class prototype descriptor"));
                }
                self.class_plan_slots(id, companion, &program)?;
                self.pending.push(Reference::Object(companion.prototype));
            }
            Some(ClassRole::Member) => {
                self.absent_function_slot(&constructor_slot)?;
                let member = classes::ClassMember::decode(
                    &self.require(&member_slot, classes::ClassMember::WIDTH)?,
                )?;
                let (owner, companion) =
                    self.class_owner(id, member.constructor, closure, &program)?;
                let Some((
                    index,
                    method @ (Op::ClassMethod {
                        function,
                        is_static,
                        ..
                    }
                    | Op::ClassPrivateMethod {
                        function,
                        is_static,
                        ..
                    }),
                )) = program.class_site_at_offset(companion.function, member.offset)
                else {
                    return Err(corrupt("missing weak reference class member site"));
                };
                let opener = program
                    .class_method_owner(companion.function as usize, index)
                    .and_then(|opener| {
                        program.class_site_offset(companion.function as usize, opener)
                    });
                let expected_home = if *is_static {
                    member.constructor
                } else {
                    companion.prototype
                };
                if *function != closure.function
                    || opener != Some(companion.opener)
                    || closure.scopes != owner.scopes
                    || home != Some(expected_home)
                {
                    return Err(corrupt("invalid weak reference class member"));
                }
                if matches!(method, Op::ClassPrivateMethod { .. }) {
                    let key =
                        private_classes::private_class_method_key(companion.scope, member.offset);
                    if ObjectId::read(&self.require(&key, 8)?)? != id {
                        return Err(corrupt("invalid weak reference private class method link"));
                    }
                    self.private_scope(member.constructor, companion)?;
                }
            }
            _ => {
                self.absent_function_slot(&constructor_slot)?;
                self.absent_function_slot(&member_slot)?;
            }
        }
        self.private_closure_captures(id, closure, &program)
    }

    fn private_closure_captures(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        if program.private_capture_count(closure.function) != Some(closure.scopes.len()) {
            return Err(corrupt("invalid weak reference closure capture count"));
        }
        for capture in program.private_captures(closure.function) {
            let prefix = closure
                .scopes
                .get(..=capture.position)
                .ok_or_else(|| corrupt("missing weak reference private capture"))?;
            let scope = prefix[capture.position];
            let raw = self.require(
                &private_classes::private_class_scope_key(scope),
                private_classes::PrivateClassScope::WIDTH,
            )?;
            let authority = private_classes::PrivateClassScope::decode(&raw)?;
            let owner = authority.constructor;
            let (owner_closure, companion) = if owner == id {
                (
                    closure.clone(),
                    self.class_constructor_slot(id, closure, program)?,
                )
            } else {
                self.class_owner(id, owner, closure, program)?
            };
            let opener =
                program.class_site_offset(capture.owner.entry as usize, capture.owner.opener);
            if companion.scope != scope
                || companion.function != capture.owner.entry
                || Some(companion.opener) != opener
                || owner_closure.scopes != prefix
                || (authority.abandonment != private_classes::PrivateClassScope::ACTIVE)
                    != (companion.lifecycle == classes::ClassLifecycle::Abandoned)
            {
                return Err(corrupt("invalid weak reference private capture authority"));
            }
        }
        Ok(())
    }

    fn absent_function_slot(&mut self, key: &PointKey) -> Result<(), StoreError> {
        if (self.length)(key)?.is_some() {
            return Err(corrupt("unexpected weak reference closure companion"));
        }
        Ok(())
    }

    fn arrow_receiver(
        &mut self,
        key: &PointKey,
        object_only: bool,
    ) -> Result<Option<Value>, StoreError> {
        let width = (self.length)(key)?
            .filter(|width| (1..=heap::promise::MAX_VALUE_BYTES).contains(width))
            .ok_or_else(|| corrupt("missing or oversized weak reference arrow receiver"))?;
        if width > heap::value::MAX_REFERENCE_BYTES && !object_only {
            // Long receivers can only be scalar payloads. They have no
            // reference to enroll, so keep the read on the metadata path.
            return Ok(None);
        }
        let value = decode_value_for_profile(
            &self.require(key, heap::value::MAX_REFERENCE_BYTES)?,
            self.profile,
        )?;
        self.pending.extend(Reference::from_value(value.clone()));
        Ok(Some(value))
    }

    fn check_function_target(&mut self, id: ObjectId) -> Result<(), StoreError> {
        let constructible = match self.header(id)? {
            Object::ConstructibleClosure
            | Object::BoundFunction {
                constructible: true,
            } => true,
            Object::Proxy(kind) => kind.is_constructible(),
            Object::Function => {
                let marker = (self.read)(&heap::object_key(id, compartment::CONSTRUCTOR), 1)?;
                compartment::check_constructor_marker(marker.as_deref(), || Ok(true))?
            }
            _ => false,
        };
        if !constructible {
            return Err(corrupt("invalid weak reference capture constructor"));
        }
        Ok(())
    }

    fn class_constructor_slot(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
    ) -> Result<classes::ClassConstructor, StoreError> {
        let record = self.require(
            &classes::class_constructor_key(id),
            classes::ClassConstructor::WIDTH,
        )?;
        let companion = classes::ClassConstructor::decode(&record)?;
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| corrupt("missing weak reference class constructor entry"))?;
        let site = program.class_site_at_offset(companion.function, companion.opener);
        let matched = match site {
            Some((_, Op::ClassBegin { constructor, .. })) => {
                *constructor == closure.function
                    && matches!(
                        function.class_role,
                        Some(ClassRole::ExplicitConstructor | ClassRole::DefaultConstructor)
                    )
            }
            Some((_, Op::DerivedClassBegin { constructor, .. })) => {
                *constructor == closure.function
                    && matches!(
                        function.class_role,
                        Some(
                            ClassRole::ExplicitDerivedConstructor
                                | ClassRole::DefaultDerivedConstructor
                        )
                    )
            }
            _ => false,
        };
        if !matched
            || companion.prototype >= id
            || companion.scope >= id
            || closure.scopes.last() != Some(&companion.scope)
            || !matches!(self.header(companion.prototype)?, Object::Ordinary)
        {
            return Err(corrupt("invalid weak reference class constructor"));
        }
        let mut scopes = std::collections::BTreeSet::new();
        for scope in &closure.scopes {
            let valid_kind = match self.header(*scope)? {
                Object::Ordinary => true,
                Object::DerivedScope => *scope != companion.scope,
                _ => false,
            };
            if *scope > companion.scope || !scopes.insert(*scope) || !valid_kind {
                return Err(corrupt("invalid weak reference class scope"));
            }
        }
        Ok(companion)
    }

    fn private_scope(
        &mut self,
        constructor: ObjectId,
        class: classes::ClassConstructor,
    ) -> Result<private_classes::PrivateClassScope, StoreError> {
        let raw = self.require(
            &private_classes::private_class_scope_key(class.scope),
            private_classes::PrivateClassScope::WIDTH,
        )?;
        let scope = private_classes::PrivateClassScope::decode(&raw)?;
        if scope.constructor != constructor
            || (scope.abandonment != private_classes::PrivateClassScope::ACTIVE)
                != (class.lifecycle == classes::ClassLifecycle::Abandoned)
        {
            return Err(corrupt("invalid weak reference private class scope"));
        }
        Ok(scope)
    }

    fn class_plan_slots(
        &mut self,
        id: ObjectId,
        class: classes::ClassConstructor,
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        let (opener, _) = program
            .class_site_at_offset(class.function, class.opener)
            .ok_or_else(|| corrupt("invalid weak reference class opener"))?;
        let plan = program
            .class_element_plan(class.function, opener)
            .ok_or_else(|| corrupt("missing weak reference class plan"))?;
        if !plan.private_declarations.is_empty() {
            let scope = self.private_scope(id, class)?;
            let sites = match class.lifecycle {
                classes::ClassLifecycle::Abandoned => plan
                    .private_method_prefix(scope.abandonment as usize)
                    .ok_or_else(|| corrupt("invalid weak reference abandoned class progress"))?,
                classes::ClassLifecycle::Complete => &plan.private_method_halves,
                classes::ClassLifecycle::Building => &[],
            };
            for &site in sites {
                let offset = program
                    .class_site_offset(class.function as usize, site)
                    .ok_or_else(|| corrupt("missing weak reference private method site"))?;
                let key = private_classes::private_class_method_key(class.scope, offset);
                let method = ObjectId::read(&self.require(&key, 8)?)?;
                let member = classes::ClassMember::decode(&self.require(
                    &classes::class_member_key(method),
                    classes::ClassMember::WIDTH,
                )?)?;
                if member.constructor != id
                    || member.offset != offset
                    || !matches!(self.header(method)?, Object::MethodFunction)
                {
                    return Err(corrupt("invalid weak reference private method authority"));
                }
                self.pending.push(Reference::Object(method));
            }
        }
        if class.lifecycle == classes::ClassLifecycle::Complete {
            for &site in &plan.computed_fields {
                let offset = program
                    .class_site_offset(class.function as usize, site)
                    .ok_or_else(|| corrupt("missing weak reference computed field site"))?;
                if matches!(
                    program.class_site_at_offset(class.function, offset),
                    Some((
                        _,
                        Op::ClassField {
                            is_static: true,
                            ..
                        }
                    ))
                ) {
                    continue;
                }
                let key = classes::class_field_key(id, offset);
                let width = (self.length)(&key)?
                    .filter(|width| (1..=classes::MAX_CLASS_FIELD_KEY_BYTES).contains(width))
                    .ok_or_else(|| {
                        corrupt("missing or oversized weak reference computed field key")
                    })?;
                if width <= heap::value::MAX_REFERENCE_BYTES {
                    let raw = self.require(&key, heap::value::MAX_REFERENCE_BYTES)?;
                    self.pending
                        .extend(Reference::from_value(classes::decode_class_field_key(
                            &raw,
                            self.profile,
                        )?));
                }
            }
        }
        Ok(())
    }

    fn class_owner(
        &mut self,
        id: ObjectId,
        constructor: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
    ) -> Result<(Closure, classes::ClassConstructor), StoreError> {
        if constructor >= id || !matches!(self.header(constructor)?, Object::ConstructibleClosure) {
            return Err(corrupt("invalid weak reference class owner"));
        }
        let owner = Closure::decode(&self.require(&closure_key(constructor), MAX_CLOSURE_BYTES)?)?;
        if closure.code != owner.code
            || closure.compartment != owner.compartment
            || closure.global != owner.global
        {
            return Err(corrupt("weak reference class owner realm or code mismatch"));
        }
        let companion = self.class_constructor_slot(constructor, &owner, program)?;
        self.pending.push(Reference::Object(constructor));
        Ok((owner, companion))
    }

    fn derived_arrow_slot(
        &mut self,
        id: ObjectId,
        scope: ObjectId,
        closure: &Closure,
        function: u32,
        target: Option<&Value>,
    ) -> Result<(), StoreError> {
        if scope >= id || !matches!(self.header(scope)?, Object::DerivedScope) {
            return Err(corrupt("invalid weak reference derived arrow scope"));
        }
        let bytes = self.require(
            &derived::derived_binding_key(scope),
            derived::MAX_DERIVED_BINDING_BYTES,
        )?;
        let binding = derived::DerivedBinding::decode(&bytes, self.profile)?;
        let program = self.program(closure.code)?;
        let (owner, companion) = self.class_owner(scope, binding.constructor, closure, &program)?;
        if companion.lifecycle != classes::ClassLifecycle::Complete
            || owner.function != function
            || !closure.scopes.starts_with(&owner.scopes)
            || closure.scopes.get(owner.scopes.len()) != Some(&scope)
            || target.is_some_and(|target| target != &binding.target)
        {
            return Err(corrupt("invalid weak reference derived arrow authority"));
        }
        if let Value::Object(target) = binding.target {
            self.check_function_target(target)?;
        }
        self.pending.push(Reference::Scope(scope));
        self.pending.extend(Reference::from_value(binding.target));
        self.pending
            .extend(binding.receiver.and_then(Reference::from_value));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
