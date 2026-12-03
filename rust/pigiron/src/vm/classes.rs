//! Private class construction and immutable Code-to-heap associations.

use std::{cell::Cell as SlotCell, rc::Rc};

use crate::{
    compiler::{
        ActiveClass, ClassElementPlan, ClassName, ClassRole, Function, MethodKind, Op,
        ScriptProgram,
    },
    heap::{
        classes::{
            class_constructor_key, class_element_arrow_key, class_field_key, class_member_key,
            decode_class_field_key, ClassConstructor, ClassLifecycle, ClassMember,
            MAX_CLASS_FIELD_KEY_BYTES,
        },
        encode_value, encoded_value_width,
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
    scoped_key, Cell, Frame, ObjectId, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult,
};

#[derive(Clone, Copy)]
struct ClassElementOwner<'a> {
    program: &'a ScriptProgram,
    constructor: ObjectId,
    companion: ClassConstructor,
    closure: &'a Closure,
}

#[derive(Clone, Copy)]
pub(super) struct LiveClass {
    pub(super) layout: ActiveClass,
    pub(super) scope: ObjectId,
    pub(super) formed: Option<(ObjectId, ClassConstructor)>,
    pub(super) has_private_scope: bool,
}

pub(super) type ClassSlot = Rc<SlotCell<LiveClass>>;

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
        program: &ScriptProgram,
        site: (u32, usize, u32),
        end: usize,
        entry: u32,
        binding: Option<&str>,
        name: &ClassName,
    ) -> VmResult<()> {
        self.class_scope(site, end, binding, false)?;
        self.form_class(program, site.0, entry, binding, name, None)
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
        self.frame.classes.push(Rc::new(SlotCell::new(LiveClass {
            scope,
            formed: None,
            has_private_scope: false,
            layout: ActiveClass {
                opener,
                byte_offset,
                end,
                preformation,
                next_member: 0,
                operand_floor: self.frame.operands.len(),
                scope_depth: self.frame.scopes.len() - self.frame.protected.scope_prefix,
            },
        })));
        Ok(())
    }

    fn form_class(
        &mut self,
        program: &ScriptProgram,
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
        let slot = self.frame.classes.last().expect("active builder").clone();
        let mut formed = slot.get();
        formed.formed = Some((constructor, companion));
        formed.layout.preformation = false;
        slot.set(formed);
        self.form_private_scope(program, &slot, constructor, companion)?;
        Ok(())
    }

    pub(super) fn class_heritage(
        &mut self,
        program: &ScriptProgram,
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
            program,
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
            .map(|slot| slot.get())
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
        self.advance_class_discovery()
    }

    pub(super) fn class_private_method(
        &mut self,
        entry: u32,
        offset: u32,
        is_static: bool,
        name: &[u16],
    ) -> VmResult<()> {
        let class = self.active_class(0)?;
        let (constructor, companion) = class
            .formed
            .ok_or_else(|| invalid_code("private method before heritage commit"))?;
        let home = if is_static {
            constructor
        } else {
            companion.prototype
        };
        let member = ClassMember {
            constructor,
            offset,
        };
        let (method, kind) = self.make_guest_callable(
            entry,
            None,
            Some(home),
            Some(ClassFormation::Member(member, Some(name))),
        )?;
        let (Value::Object(method), Some(_)) = (method, kind) else {
            return Err(invalid_code("private method is not a guest method"));
        };
        self.write_private_method(class.scope, offset, method)?;
        self.advance_class_discovery()
    }

    pub(super) fn class_field(&mut self, offset: u32, computed: bool) -> VmResult<()> {
        let class = self.active_class(usize::from(computed))?;
        let (constructor, _) = class
            .formed
            .ok_or_else(|| invalid_code("field before heritage commit"))?;
        if computed {
            let value = self.pop()?;
            match &value {
                Value::String(_) | Value::Symbol(_) => {}
                Value::DynamicSymbol(id) => {
                    self.validate_dynamic_symbol(*id)?;
                }
                _ => return Err(invalid_code("noncanonical active class field key")),
            }
            let width = encoded_value_width(&value);
            if width > MAX_CLASS_FIELD_KEY_BYTES {
                return Err(Stop::Resource("string-code-units"));
            }
            self.charge(1 + width as u64)?;
            self.heap.group().stage(
                &[Change::Put(
                    class_field_key(constructor, offset),
                    encode_value(&value),
                )],
                &[],
            )?;
        }
        self.advance_class_discovery()
    }

    pub(super) fn class_element_declaration(&mut self) -> VmResult<()> {
        if self.active_class(0)?.formed.is_none() {
            return Err(invalid_code("class element before heritage commit"));
        }
        self.advance_class_discovery()
    }

    fn advance_class_discovery(&mut self) -> VmResult<()> {
        let slot = self
            .frame
            .classes
            .last()
            .ok_or_else(|| invalid_code("missing class discovery slot"))?;
        let mut class = slot.get();
        class.layout.next_member += 1;
        slot.set(class);
        Ok(())
    }

    pub(super) fn class_field_make_named(&mut self, entry: u32) -> VmResult<Value> {
        let key = self
            .frame
            .field_key
            .take()
            .ok_or_else(|| invalid_code("missing active field key"))?;
        let result = self.make_literal_callable(entry, Some(&key), None);
        self.frame.field_key = Some(key);
        result.map(|(value, _)| value)
    }

    pub(super) fn read_class_field_key(
        &mut self,
        constructor: ObjectId,
        offset: u32,
    ) -> VmResult<PropertyKey> {
        self.charge(1)?;
        let bytes = read_point(
            self.heap.group(),
            class_field_key(constructor, offset),
            MAX_CLASS_FIELD_KEY_BYTES,
        )?
        .ok_or_else(|| invalid_code("missing computed class field key"))?;
        self.charge(bytes.len() as u64)?;
        let key = PropertyKey::from_value(decode_class_field_key(&bytes, self.profile)?)?;
        self.validate_dynamic_key(&key)?;
        Ok(key)
    }

    fn class_field_offset(program: &ScriptProgram, owner: u32, site: usize) -> VmResult<u32> {
        program
            .class_site_offset(owner as usize, site)
            .ok_or_else(|| invalid_code("missing verified class field offset"))
    }

    fn delete_class_field_key(&mut self, constructor: ObjectId, offset: u32) -> VmResult<()> {
        self.charge(1)?;
        self.heap
            .group()
            .stage(&[Change::Delete(class_field_key(constructor, offset))], &[])?;
        Ok(())
    }

    fn class_element(
        &mut self,
        owner: ClassElementOwner<'_>,
        receiver: &Value,
        private_receiver_authenticated: &mut bool,
        site: usize,
        static_cursor: Option<&mut usize>,
    ) -> VmResult<()> {
        let ClassElementOwner {
            program,
            constructor,
            companion,
            ..
        } = owner;
        self.charge(1)?;
        let ops = if companion.function == 0 {
            program.ops()
        } else {
            &program.functions()[(companion.function - 1) as usize].ops
        };
        match ops.get(site) {
            Some(Op::ClassField {
                initializer,
                is_static,
                key,
            }) => {
                let field_key = match key {
                    Some(units) => {
                        self.charge_units(units.len())?;
                        PropertyKey::String(units.clone())
                    }
                    None => {
                        let offset = Self::class_field_offset(program, companion.function, site)?;
                        let key = self.read_class_field_key(constructor, offset)?;
                        if let Some(cursor) = static_cursor {
                            self.delete_class_field_key(constructor, offset)?;
                            *cursor += 1;
                        }
                        key
                    }
                };
                let (value, field_key) = if let Some(entry) = initializer {
                    let (value, key) = self.run_class_element(
                        owner,
                        if *is_static {
                            constructor
                        } else {
                            companion.prototype
                        },
                        receiver,
                        *entry,
                        Some(field_key),
                    )?;
                    (
                        value,
                        key.ok_or_else(|| invalid_code("field entry lost its key"))?,
                    )
                } else {
                    (Value::Undefined, field_key)
                };
                self.define_class_field(receiver, &field_key, &value)
            }
            Some(Op::ClassPrivateField {
                initializer,
                is_static,
                name,
            }) => {
                let ordinal = program
                    .class_private_declaration(companion.function, site)
                    .ok_or_else(|| invalid_code("missing private field ordinal"))?;
                let value = if let Some(entry) = initializer {
                    let home = if *is_static {
                        constructor
                    } else {
                        companion.prototype
                    };
                    self.run_class_element(
                        owner,
                        home,
                        receiver,
                        *entry,
                        Some(PropertyKey::String(name.clone())),
                    )?
                    .0
                } else {
                    Value::Undefined
                };
                self.attach_private_field(
                    companion,
                    receiver,
                    private_receiver_authenticated,
                    ordinal,
                    value,
                    *is_static,
                )
            }
            Some(Op::ClassStaticBlock(entry)) => {
                self.run_class_element(owner, constructor, receiver, *entry, None)?;
                Ok(())
            }
            _ => Err(invalid_code("invalid verified class element site")),
        }
    }

    fn run_class_element(
        &mut self,
        owner: ClassElementOwner<'_>,
        home: ObjectId,
        receiver: &Value,
        entry: u32,
        field_key: Option<PropertyKey>,
    ) -> VmResult<(Value, Option<PropertyKey>)> {
        let ClassElementOwner {
            program,
            constructor,
            closure,
            ..
        } = owner;
        self.with_call_depth(|vm| {
            vm.charge(1)?;
            vm.charge(closure.scopes.len() as u64)?;
            let mut scopes = closure.scopes.clone();
            if field_key.is_none() {
                vm.charge(1)?;
                let parameter_scope = vm.heap.allocate(ObjectKind::Ordinary)?;
                vm.charge(1)?;
                let arguments = vm.create_strict_arguments(&[])?;
                vm.heap.group().stage(
                    &[super::closures::arguments_cell(
                        parameter_scope,
                        arguments,
                        false,
                    )],
                    &[],
                )?;
                scopes.push(parameter_scope);
            }
            let mut frame = Frame::new(
                closure.compartment,
                closure.global,
                receiver.clone(),
                Some(closure.code),
                scopes,
            );
            frame.method_home = Some(home);
            frame.element_origin = Some(constructor);
            frame.field_key = field_key;
            let caller = std::mem::replace(&mut vm.frame, frame);
            let result = vm.execute(program, entry as usize);
            let frame = std::mem::replace(&mut vm.frame, caller);
            result.map(|value| (value, frame.field_key))
        })
    }

    pub(super) fn instance_field_plan(
        program: &ScriptProgram,
        companion: ClassConstructor,
    ) -> VmResult<&ClassElementPlan> {
        let (opener, _) = program
            .class_site_at_offset(companion.function, companion.opener)
            .ok_or_else(|| invalid_code("missing instance plan opener"))?;
        program
            .class_element_plan(companion.function, opener)
            .ok_or_else(|| invalid_code("missing instance field plan"))
    }

    pub(super) fn check_class_point_owner(&mut self, owner: ObjectId) -> VmResult<()> {
        self.charge(1)?;
        if owner > self.heap.derived_object_frontier()? {
            return Err(invalid_code("class point owner exceeds object frontier"));
        }
        Ok(())
    }

    pub(super) fn initialize_instance_fields(
        &mut self,
        program: &ScriptProgram,
        constructor: ObjectId,
        companion: ClassConstructor,
        closure: &Closure,
        receiver: &Value,
        grant_checked: bool,
    ) -> VmResult<()> {
        if !self.profile.supports_public_class_elements() {
            return Ok(());
        }
        let plan = Self::instance_field_plan(program, companion)?;
        if (!plan.instance_fields.is_empty() || !plan.instance_private_methods.is_empty())
            && !grant_checked
        {
            self.validate_derived_closure_grant(closure.compartment, program)?;
        }
        let mut private_receiver_authenticated = false;
        if self.profile.supports_private_class_elements() {
            self.attach_private_methods(
                program,
                companion,
                receiver,
                &mut private_receiver_authenticated,
                false,
            )?;
        }
        for &site in &plan.instance_fields {
            self.class_element(
                ClassElementOwner {
                    program,
                    constructor,
                    companion,
                    closure,
                },
                receiver,
                &mut private_receiver_authenticated,
                site,
                None,
            )?;
        }
        Ok(())
    }

    pub(super) fn class_end(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        end: usize,
        ops: &[Op],
    ) -> VmResult<Value> {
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
        let plan = if self.profile.supports_public_class_elements() {
            let plan = program
                .class_element_plan(function as u32, class.layout.opener)
                .ok_or_else(|| invalid_code("missing verified class plan"))?;
            if plan.discovery.len() != class.layout.next_member {
                return Err(invalid_code("incomplete class discovery"));
            }
            Some(plan)
        } else {
            None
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
        self.release_private_owner(class)?;
        self.frame.classes.pop();
        let receiver = Value::Object(constructor);
        let mut private_receiver_authenticated = true;
        if self.profile.supports_private_class_elements() {
            self.attach_private_methods(
                program,
                companion,
                &receiver,
                &mut private_receiver_authenticated,
                true,
            )?;
        }
        if let Some(plan) = plan.filter(|plan| !plan.static_elements.is_empty()) {
            self.charge(1)?;
            let closure = self.read_closure(constructor)?;
            self.validate_derived_closure_grant(closure.compartment, program)?;
            let mut cursor = 0;
            for &site in &plan.static_elements {
                if let Err(stop) = self.class_element(
                    ClassElementOwner {
                        program,
                        constructor,
                        companion,
                        closure: &closure,
                    },
                    &receiver,
                    &mut private_receiver_authenticated,
                    site,
                    Some(&mut cursor),
                ) {
                    if matches!(stop, Stop::Abrupt(_) | Stop::Throw(_)) {
                        for &pending in &plan.computed_static_fields[cursor..] {
                            let offset =
                                Self::class_field_offset(program, companion.function, pending)?;
                            self.delete_class_field_key(constructor, offset)?;
                        }
                    }
                    return Err(stop);
                }
            }
        }
        Ok(receiver)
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
        while let Some(class) = self.frame.classes.last().map(|slot| slot.get()) {
            if destination
                .is_some_and(|target| class.layout.opener < target && target <= class.layout.end)
            {
                break;
            }
            if let Some((constructor, mut companion)) = class.formed {
                if self.profile.supports_public_class_elements() {
                    let code = self
                        .frame
                        .code
                        .ok_or_else(|| invalid_code("missing abandoned class code"))?;
                    let program = self.load_closure_program(code)?;
                    let keys = program
                        .class_element_plan(companion.function, class.layout.opener)
                        .and_then(|plan| plan.computed_prefix(class.layout.next_member))
                        .ok_or_else(|| {
                            invalid_code("invalid abandoned class discovery progress")
                        })?;
                    for &site in keys {
                        let offset = Self::class_field_offset(&program, companion.function, site)?;
                        self.delete_class_field_key(constructor, offset)?;
                    }
                }
                self.abandon_private_scope(class)?;
                companion.lifecycle = ClassLifecycle::Abandoned;
                self.write_class_companion(constructor, companion)?;
            }
            self.frame.classes.pop();
        }
        Ok(())
    }

    pub(super) fn restore_class_element_origin(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
        home: Option<ObjectId>,
        receiver: Option<&Value>,
    ) -> VmResult<Option<ObjectId>> {
        if program.class_arrow_home(closure.function).is_none() {
            return Ok(None);
        }
        self.charge(1)?;
        let origin = read_point(self.heap.group(), class_element_arrow_key(id), 8)?
            .ok_or_else(|| invalid_code("missing synthetic class arrow origin"))?;
        let constructor = ObjectId::read(&origin)?;
        let receiver =
            receiver.ok_or_else(|| invalid_code("missing synthetic class arrow receiver"))?;
        self.validate_class_element_arrow(id, closure, program, constructor, home, receiver)?;
        Ok(Some(constructor))
    }

    pub(super) fn validate_class_element_arrow(
        &mut self,
        id: ObjectId,
        arrow: &Closure,
        program: &ScriptProgram,
        constructor: ObjectId,
        home: Option<ObjectId>,
        receiver: &Value,
    ) -> VmResult<()> {
        let site = program
            .class_arrow_home(arrow.function)
            .ok_or_else(|| invalid_code("unverified synthetic class arrow origin"))?;
        self.charge(1)?;
        let frontier = self.heap.derived_object_frontier()?;
        if constructor >= id || id > frontier {
            return Err(invalid_code("invalid class element arrow allocation order"));
        }
        self.charge(1)?;
        let closure = self.read_closure(constructor)?;
        if closure.code != arrow.code
            || closure.compartment != arrow.compartment
            || closure.global != arrow.global
        {
            return Err(invalid_code("class element arrow realm or Code mismatch"));
        }
        let (companion, _) = self.validate_class_constructor(
            constructor,
            &closure,
            program,
            Some(ClassLifecycle::Complete),
        )?;
        if companion.function != site.owner
            || program.class_site_offset(site.owner as usize, site.opener) != Some(companion.opener)
        {
            return Err(invalid_code(
                "class element arrow has an incorrect defining opener",
            ));
        }
        let opener = program.class_site_at_offset(companion.function, companion.opener);
        if matches!(opener, Some((_, Op::ClassBegin { .. }))) {
            self.validate_derived_closure_grant(closure.compartment, program)?;
        }
        for (index, capture) in closure.scopes.iter().enumerate() {
            self.charge(1)?;
            if arrow.scopes.get(index) != Some(capture) {
                return Err(invalid_code("class element arrow capture prefix mismatch"));
            }
        }
        if site.is_static {
            if home != Some(constructor) || receiver != &Value::Object(constructor) {
                return Err(invalid_code(
                    "class element arrow has an invalid static context",
                ));
            }
        } else {
            if home != Some(companion.prototype)
                || !matches!(receiver, Value::Object(_) | Value::Native(_))
            {
                return Err(invalid_code(
                    "class element arrow has an invalid instance context",
                ));
            }
            let identity = match receiver {
                Value::Object(id)
                | Value::Native(crate::heap::Native::ByteOut { identity: id, .. }) => Some(*id),
                _ => None,
            };
            if identity.is_some_and(|id| id > frontier) {
                return Err(invalid_code(
                    "class element receiver exceeds object frontier",
                ));
            }
            self.check_derived_object_reference(receiver)?;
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
            Some(ClassRole::FieldInitializer | ClassRole::StaticBlock) => Err(invalid_code(
                "private class element dispatched from a closure",
            )),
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
        let home =
            self.validate_class_member_site(id, closure, program, member, companion, &constructor)?;
        if self.profile.supports_private_class_elements()
            && matches!(
                program.class_site_at_offset(companion.function, member.offset),
                Some((_, Op::ClassPrivateMethod { .. }))
            )
        {
            self.validate_private_method_link(member, companion, id)?;
        }
        Ok(home)
    }

    pub(super) fn validate_class_member_site(
        &mut self,
        id: ObjectId,
        closure: &Closure,
        program: &ScriptProgram,
        member: ClassMember,
        companion: ClassConstructor,
        constructor: &Closure,
    ) -> VmResult<ObjectId> {
        let (index, method) = program
            .class_site_at_offset(companion.function, member.offset)
            .ok_or_else(|| invalid_code("missing class member site"))?;
        let (Op::ClassMethod {
            function,
            is_static,
            ..
        }
        | Op::ClassPrivateMethod {
            function,
            is_static,
            ..
        }) = method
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

    pub(super) fn compare_class_captures(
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
        if self.profile.supports_public_class_elements() {
            let plan = frame
                .program
                .class_element_plan(companion.function, layout.opener)
                .ok_or_else(|| invalid_code("missing restored class discovery plan"))?;
            if !plan.computed_fields.is_empty() {
                self.check_class_point_owner(constructor)?;
            }
            let keys = plan
                .computed_prefix(layout.next_member)
                .ok_or_else(|| invalid_code("invalid restored class discovery progress"))?;
            if !keys.is_empty() {
                self.validate_derived_closure_grant(closure.compartment, frame.program)?;
            }
            for &site in keys {
                let offset = Self::class_field_offset(frame.program, companion.function, site)?;
                self.read_class_field_key(constructor, offset)?;
            }
        }
        Ok(LiveClass {
            layout,
            scope: companion.scope,
            formed: Some((constructor, companion)),
            has_private_scope: false,
        })
    }
}
