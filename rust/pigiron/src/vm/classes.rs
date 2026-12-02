//! Private class construction and immutable Code-to-heap associations.

use crate::{
    compiler::{ActiveClass, ClassName, ClassRole, Function, MethodKind, Op, ScriptProgram},
    heap::{
        classes::{
            class_constructor_key, class_member_key, ClassConstructor, ClassLifecycle, ClassMember,
        },
        method_home::method_home_key,
        OwnProperty,
    },
    store::Change,
};

use super::{
    closures::{ClassFormation, Closure},
    compartment_key, invalid_code,
    object_literal::AccessorKey,
    read_point,
    realm::PropertyKey,
    scoped_key, Cell, ObjectId, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult,
};

#[derive(Clone, Copy)]
pub(super) struct LiveClass {
    pub(super) layout: ActiveClass,
    pub(super) scope: ObjectId,
    pub(super) formed: Option<(ObjectId, ClassConstructor)>,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn private_region_count(&self) -> usize {
        self.frame.classes.len()
            + self.frame.object_literals.len()
            + self.frame.spreads.len()
            + self.frame.loops.len()
            + self.frame.patterns.len()
            + self.frame.protected.active.len()
    }

    pub(super) fn class_begin(
        &mut self,
        site: (u32, usize, u32),
        end: usize,
        entry: u32,
        binding: Option<&str>,
        name: &ClassName,
    ) -> VmResult<()> {
        self.class_scope(site, end, binding, false)?;
        self.form_class(site.0, entry, binding, name, None)
    }

    pub(super) fn class_scope(
        &mut self,
        (_, opener, byte_offset): (u32, usize, u32),
        end: usize,
        binding: Option<&str>,
        preformation: bool,
    ) -> VmResult<()> {
        if self.private_region_count() >= 256 {
            return Err(Stop::Resource("private-regions"));
        }
        self.charge(1)?;
        let scope = self.heap.allocate(ObjectKind::Ordinary)?;
        if let Some(binding) = binding {
            self.add_cell(scoped_key(scope, binding), false, None)?;
        }
        self.frame.scopes.push(Some(scope));
        self.frame.classes.push(LiveClass {
            scope,
            formed: None,
            layout: ActiveClass {
                opener,
                byte_offset,
                end,
                preformation,
                next_member: 0,
                operand_floor: self.frame.operands.len(),
                scope_depth: self.frame.scopes.len() - self.frame.protected.scope_prefix,
            },
        });
        Ok(())
    }

    fn form_class(
        &mut self,
        function: u32,
        entry: u32,
        binding: Option<&str>,
        name: &ClassName,
        parents: Option<(Value, Value)>,
    ) -> VmResult<()> {
        let class = self.active_class(0)?;
        self.charge(1)?;
        let prototype = self.heap.allocate(ObjectKind::Ordinary)?;
        if let Some((_, parent)) = &parents {
            if *parent != self.realm_intrinsic("Object.prototype") {
                self.charge(1)?;
                self.heap.set_prototype_override(prototype, parent)?;
            }
        }
        let companion = ClassConstructor {
            function,
            opener: class.layout.byte_offset,
            prototype,
            scope: class.scope,
            lifecycle: ClassLifecycle::Building,
        };
        let (constructor, _) = self.make_guest_callable(
            entry,
            None,
            None,
            Some(ClassFormation::Constructor(companion, name, binding)),
        )?;
        let Value::Object(constructor) = constructor else {
            return Err(invalid_code("class constructor is not an object"));
        };
        if let Some((parent, _)) = &parents {
            if *parent != self.realm_intrinsic("Function.prototype") {
                self.charge(1)?;
                self.heap.set_prototype_override(constructor, parent)?;
            }
        }
        let class = self.frame.classes.last_mut().expect("active builder");
        class.formed = Some((constructor, companion));
        class.layout.preformation = false;
        Ok(())
    }

    pub(super) fn class_heritage(
        &mut self,
        function: usize,
        index: usize,
        ops: &[Op],
    ) -> VmResult<()> {
        let class = self.active_class(1)?;
        let Some(Op::DerivedClassBegin {
            constructor,
            binding,
            name,
            heritage,
            ..
        }) = ops.get(class.layout.opener)
        else {
            return Err(invalid_code("missing derived class opener"));
        };
        if !class.layout.preformation || *heritage as usize != index {
            return Err(invalid_code("invalid class heritage stage"));
        }
        let superclass = self.pop()?;
        self.charge(1)?;
        let parents = if superclass == Value::Null {
            (self.realm_intrinsic("Function.prototype"), Value::Null)
        } else {
            self.charge(1)?;
            if !self.is_constructor(&superclass)? {
                return Err(Stop::TYPE_ERROR);
            }
            self.charge(1)?;
            let parent =
                self.get_property_with_edges(&superclass, &super::key_units("prototype"), true)?;
            if !matches!(parent, Value::Null | Value::Object(_) | Value::Native(_)) {
                return Err(Stop::TYPE_ERROR);
            }
            (superclass, parent)
        };
        self.form_class(
            function as u32,
            *constructor,
            binding.as_deref(),
            name,
            Some(parents),
        )
    }

    pub(super) fn class_key(&mut self) -> VmResult<()> {
        if self.active_class(1)?.formed.is_none() {
            return Err(invalid_code("class key before heritage commit"));
        }
        let operand = self.pop()?;
        let key = self.binding_property_key(&operand)?;
        self.push(key.into_value())
    }

    fn active_class(&self, extra_operands: usize) -> VmResult<LiveClass> {
        let class = self
            .frame
            .classes
            .last()
            .copied()
            .ok_or_else(|| invalid_code("missing active class builder"))?;
        if class.layout.operand_floor + extra_operands != self.frame.operands.len()
            || self.frame.scopes.len()
                != self.frame.protected.scope_prefix + class.layout.scope_depth
            || self.frame.scopes.last() != Some(&Some(class.scope))
        {
            return Err(invalid_code("invalid active class layout"));
        }
        Ok(class)
    }

    pub(super) fn class_method(
        &mut self,
        entry: u32,
        offset: u32,
        is_static: bool,
        key: Option<&[u16]>,
    ) -> VmResult<()> {
        let computed = key.is_none();
        let class = self.active_class(usize::from(computed))?;
        let computed_key = computed
            .then(|| self.pop().and_then(PropertyKey::from_value))
            .transpose()?;
        let (constructor, companion) = class
            .formed
            .ok_or_else(|| invalid_code("class member before heritage commit"))?;
        let home = if is_static {
            constructor
        } else {
            companion.prototype
        };
        let companion = ClassMember {
            constructor,
            offset,
        };
        let (method, kind) = self.make_guest_callable(
            entry,
            computed_key.as_ref(),
            Some(home),
            Some(ClassFormation::Member(companion, key)),
        )?;
        if let Some(key) = &computed_key {
            self.charge_computed_key(key)?;
        }
        let defined = match kind {
            Some(MethodKind::Ordinary) => {
                self.charge(1)?;
                let string = key.or(match &computed_key {
                    Some(PropertyKey::String(key)) => Some(key.as_slice()),
                    _ => None,
                });
                if let Some(key) = string {
                    self.heap
                        .define_data_property(home, key, &method, true, false, true)?
                } else {
                    let key =
                        computed_key.ok_or_else(|| invalid_code("missing computed member key"))?;
                    self.validate_dynamic_key(&key)?;
                    self.heap.define_symbol_data_property(
                        home,
                        key.symbol_key().unwrap(),
                        &method,
                        true,
                        false,
                        true,
                    )?
                }
            }
            Some(kind @ (MethodKind::Getter | MethodKind::Setter)) => {
                let key = match &computed_key {
                    Some(key) => AccessorKey::Computed(key),
                    None => AccessorKey::Literal(key.expect("literal member key")),
                };
                self.define_literal_accessor(home, key, method, kind, true)?
            }
            None => return Err(invalid_code("class member entry is not a method")),
        };
        if !defined {
            return Err(Stop::TYPE_ERROR);
        }
        self.frame
            .classes
            .last_mut()
            .expect("active builder")
            .layout
            .next_member += 1;
        Ok(())
    }

    pub(super) fn class_end(&mut self, end: usize, ops: &[Op]) -> VmResult<Value> {
        let class = self.active_class(0)?;
        let (constructor, mut companion) = class
            .formed
            .ok_or_else(|| invalid_code("class end before heritage commit"))?;
        if class.layout.end != end {
            return Err(invalid_code("incorrect class end"));
        }
        let Some(Op::ClassBegin { binding, .. } | Op::DerivedClassBegin { binding, .. }) =
            ops.get(class.layout.opener)
        else {
            return Err(invalid_code("missing active class opener"));
        };
        self.leave_scope()?;
        if let Some(binding) = binding {
            self.add_cell(
                scoped_key(class.scope, binding),
                false,
                Some(Value::Object(constructor)),
            )?;
        }
        companion.lifecycle = ClassLifecycle::Complete;
        self.write_class_companion(constructor, companion)?;
        self.frame.classes.pop();
        Ok(Value::Object(constructor))
    }

    fn write_class_companion(
        &mut self,
        constructor: ObjectId,
        companion: ClassConstructor,
    ) -> VmResult<()> {
        self.charge(1)?;
        self.heap.group().stage(
            &[Change::Put(
                class_constructor_key(constructor),
                companion.encode(),
            )],
            &[],
        )?;
        Ok(())
    }

    pub(super) fn retire_classes_to(&mut self, destination: Option<usize>) -> VmResult<()> {
        while let Some(class) = self.frame.classes.last().copied() {
            if destination
                .is_some_and(|target| class.layout.opener < target && target <= class.layout.end)
            {
                break;
            }
            if let Some((constructor, mut companion)) = class.formed {
                companion.lifecycle = ClassLifecycle::Abandoned;
                self.write_class_companion(constructor, companion)?;
            }
            self.frame.classes.pop();
        }
        Ok(())
    }

    pub(super) fn invocation_method_home(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
        function: &Function,
        charge_home: bool,
    ) -> VmResult<Option<ObjectId>> {
        match function.class_role {
            None => self.restore_method_home(id, function, charge_home),
            Some(
                ClassRole::ExplicitConstructor
                | ClassRole::DefaultConstructor
                | ClassRole::ExplicitDerivedConstructor
                | ClassRole::DefaultDerivedConstructor,
            ) => {
                let (_, home) = self.validate_class_constructor(
                    id,
                    closure,
                    program,
                    Some(ClassLifecycle::Complete),
                )?;
                Ok(home)
            }
            Some(ClassRole::Member) => self
                .validate_class_member(id, closure, program, Some(ClassLifecycle::Complete))
                .map(Some),
        }
    }

    pub(super) fn validate_class_constructor(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
        lifecycle: Option<ClassLifecycle>,
    ) -> VmResult<(ClassConstructor, Option<ObjectId>)> {
        self.charge(1)?;
        let companion = ClassConstructor::decode(
            &read_point(
                self.heap.group(),
                class_constructor_key(id),
                ClassConstructor::WIDTH,
            )?
            .ok_or_else(|| invalid_code("missing class constructor companion"))?,
        )?;
        let (_, op) = program
            .class_site_at_offset(companion.function, companion.opener)
            .ok_or_else(|| invalid_code("missing class constructor site"))?;
        let (constructor, binding, derived) = match op {
            Op::ClassBegin {
                constructor,
                binding,
                ..
            } => (constructor, binding, false),
            Op::DerivedClassBegin {
                constructor,
                binding,
                ..
            } => (constructor, binding, true),
            _ => return Err(invalid_code("invalid class constructor formation site")),
        };
        if derived {
            self.validate_derived_closure_grant(closure.compartment, program)?;
        }
        if *constructor != closure.function
            || lifecycle.is_some_and(|expected| companion.lifecycle != expected)
            || program.identity() != Some(closure.code)
        {
            return Err(invalid_code(
                "class constructor disagrees with its defining site",
            ));
        }
        let function = program
            .functions()
            .get((closure.function - 1) as usize)
            .ok_or_else(|| invalid_code("missing class entry"))?;
        self.charge(1)?;
        if !self.heap.is_constructible_guest_function(id)? {
            return Err(invalid_code(
                "class constructor lacks its constructible kind",
            ));
        }
        self.validate_class_realm(closure)?;
        if companion.prototype >= id || companion.scope >= id {
            return Err(invalid_code("invalid class allocation order"));
        }
        self.charge(1)?;
        if !self.heap.is_bare_ordinary(companion.prototype)? {
            return Err(invalid_code("invalid class prototype kind"));
        }
        self.charge(1)?;
        if closure.scopes.last() != Some(&companion.scope) {
            return Err(invalid_code("missing captured class scope"));
        }
        let mut unique_scopes = std::collections::BTreeSet::new();
        for captured in &closure.scopes {
            self.charge(1)?;
            if *captured > companion.scope || !unique_scopes.insert(*captured) {
                return Err(invalid_code("invalid class scope order or identity"));
            }
            self.charge(1)?;
            if self.heap.kind(*captured)? != ObjectKind::Ordinary {
                return Err(invalid_code("invalid class capture kind"));
            }
        }
        if let Some(binding) = binding {
            self.charge(1)?;
            let expected =
                (companion.lifecycle == ClassLifecycle::Complete).then_some(Value::Object(id));
            if !matches!(
                self.read_cell(scoped_key(companion.scope, binding))?,
                Some(Cell { mutable: false, value }) if value == expected
            ) {
                return Err(invalid_code("invalid immutable class name cell"));
            }
        }
        self.charge(1)?;
        if !matches!(
            self.heap.class_prototype_descriptor(id)?,
            Some(OwnProperty::DataDescriptor {
                value: Value::Object(prototype),
                writable: false,
                enumerable: false,
                configurable: false,
            }) if prototype == companion.prototype
        ) {
            return Err(invalid_code("invalid fixed class prototype descriptor"));
        }
        self.charge(1)?;
        let home = match (function.class_role, derived) {
            (Some(ClassRole::ExplicitConstructor), false)
            | (Some(ClassRole::ExplicitDerivedConstructor), true) => {
                let home = self.heap.read_method_home_identity(id)?;
                if home != companion.prototype {
                    return Err(invalid_code("incorrect explicit class constructor home"));
                }
                Some(home)
            }
            (Some(ClassRole::DefaultConstructor), false)
            | (Some(ClassRole::DefaultDerivedConstructor), true) => {
                if read_point(self.heap.group(), method_home_key(id), 8)?.is_some() {
                    return Err(invalid_code("default class constructor has a home"));
                }
                None
            }
            _ => return Err(invalid_code("invalid constructor role")),
        };
        Ok((companion, home))
    }

    pub(super) fn validate_class_realm(&mut self, closure: &Closure) -> VmResult<()> {
        self.charge(1)?;
        let global = read_point(self.heap.group(), compartment_key(closure.compartment), 8)?
            .as_deref()
            .map(ObjectId::read)
            .transpose()?;
        if global != Some(closure.global) {
            return Err(invalid_code("class closure compartment mismatch"));
        }
        self.charge(1)?;
        if !self.heap.is_bare_ordinary(closure.global)? {
            return Err(invalid_code("class closure global kind mismatch"));
        }
        Ok(())
    }

    pub(super) fn validate_class_member(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
        lifecycle: Option<ClassLifecycle>,
    ) -> VmResult<ObjectId> {
        self.charge(1)?;
        if !self.heap.is_method_function(id)? {
            return Err(invalid_code("class member lacks its method kind"));
        }
        self.charge(1)?;
        let member = ClassMember::decode(
            &read_point(self.heap.group(), class_member_key(id), ClassMember::WIDTH)?
                .ok_or_else(|| invalid_code("missing class member companion"))?,
        )?;
        if member.constructor >= id {
            return Err(invalid_code("invalid class member allocation order"));
        }
        self.charge(1)?;
        let constructor = self.read_closure(member.constructor)?;
        let (companion, _) =
            self.validate_class_constructor(member.constructor, &constructor, program, lifecycle)?;
        let (index, method) = program
            .class_site_at_offset(companion.function, member.offset)
            .ok_or_else(|| invalid_code("missing class member site"))?;
        let Op::ClassMethod {
            function,
            is_static,
            ..
        } = method
        else {
            return Err(invalid_code("class member does not point to ClassMethod"));
        };
        let opener = program
            .class_method_owner(companion.function as usize, index)
            .and_then(|opener| program.class_site_offset(companion.function as usize, opener));
        if *function != closure.function
            || opener != Some(companion.opener)
            || closure.code != constructor.code
            || closure.compartment != constructor.compartment
            || closure.global != constructor.global
        {
            return Err(invalid_code(
                "class member disagrees with its defining site",
            ));
        }
        self.compare_class_captures(&constructor.scopes, closure.scopes.iter().copied())?;
        let expected = if *is_static {
            member.constructor
        } else {
            companion.prototype
        };
        self.charge(1)?;
        let home = self.heap.read_method_home_identity(id)?;
        if home != expected {
            return Err(invalid_code("incorrect class member home"));
        }
        Ok(home)
    }

    fn compare_class_captures(
        &mut self,
        captures: &[ObjectId],
        mut actual: impl Iterator<Item = ObjectId>,
    ) -> VmResult<()> {
        for capture in captures {
            self.charge(1)?;
            if actual.next() != Some(*capture) {
                return Err(invalid_code("class capture identity mismatch"));
            }
        }
        if actual.next().is_some() {
            return Err(invalid_code("excess class capture"));
        }
        Ok(())
    }

    pub(super) fn restore_class(
        &mut self,
        layout: ActiveClass,
        constructor: ObjectId,
        frame: &super::async_functions::ClassFrame<'_>,
    ) -> VmResult<LiveClass> {
        self.charge(1)?;
        let closure = self.read_closure(constructor)?;
        let (companion, _) = self.validate_class_constructor(
            constructor,
            &closure,
            frame.program,
            Some(ClassLifecycle::Building),
        )?;
        if closure.code != frame.header.artifact
            || closure.compartment != frame.header.home.0
            || closure.global != frame.header.global
            || companion.function != frame.header.function
            || companion.opener != layout.byte_offset
        {
            return Err(invalid_code(
                "suspended class disagrees with its frame code",
            ));
        }
        let end = frame
            .scope_prefix
            .checked_add(layout.scope_depth)
            .ok_or_else(|| invalid_code("suspended class scope overflow"))?;
        let captures = frame
            .scopes
            .get(..end)
            .ok_or_else(|| invalid_code("invalid suspended class scope position"))?;
        self.charge(1)?;
        if captures.last() != Some(&Some(companion.scope)) {
            return Err(invalid_code("invalid suspended class scope identity"));
        }
        self.compare_class_captures(&closure.scopes, captures.iter().flatten().copied())?;
        Ok(LiveClass {
            layout,
            scope: companion.scope,
            formed: Some((constructor, companion)),
        })
    }
}
