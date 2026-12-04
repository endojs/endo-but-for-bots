//! Bounded joins for complete native-68 classes. Plans are
//! checked in discovery and declaration quanta before their edges are used.

use core::ops::Bound;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

use super::{
    authority,
    classes::{self, FieldKey, PrivateSlot, Role},
    closure_relationships::{CodeSite, SiteObligations},
    closures,
    references::LocalNode,
    Identity, PROFILE,
};
use crate::{
    compiler::{ClassElementPlan, ClassRole, Op, ScriptProgram},
    heap::{
        classes::{ClassConstructor, ClassLifecycle, ClassMember},
        corrupt, decode_admitted_object,
        derived::DERIVED_BINDING_PREFIX,
        method_home,
        private_classes::PrivateClassScope,
        property::{self, OwnProperty},
        symbol, DynamicSymbolId, Object, ObjectId, Value,
    },
    store::{problem, PointKey, Space, StoreError, StoreErrorKind},
    vm::closures::Closure,
};
use LocalNode::Object as Obj;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Constructor(ObjectId),
    Member(ObjectId),
    Field(ObjectId, u32),
    Arrow(ObjectId),
    PrivateScope(ObjectId),
    PrivateMethod(ObjectId, u32),
    Element(LocalNode, ObjectId, u32),
    DerivedScope(ObjectId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PlanCursor {
    pub(crate) artifact: [u8; 32],
    owner: ObjectId,
    opener: usize,
    discovery: usize,
    declaration: usize,
    previous_fields: [Option<u32>; 2],
    previous_instance_method: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Joined {
    edges: [Option<(LocalNode, LocalNode)>; 2],
    pub(crate) plan: Option<PlanCursor>,
}

impl Joined {
    fn links(from: LocalNode, one: LocalNode, two: Option<LocalNode>) -> Self {
        Self {
            edges: [Some((from, one)), two.map(|node| (from, node))],
            plan: None,
        }
    }

    pub(crate) fn edges(self) -> impl Iterator<Item = (LocalNode, LocalNode)> {
        self.edges.into_iter().flatten()
    }
}

#[derive(Clone, Copy)]
struct Element {
    receiver: Identity,
    slot: PrivateSlot,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct NameCell {
    mutable: bool,
    initialized: bool,
    value: Option<Identity>,
}

#[derive(Clone, Copy)]
struct DerivedScope {
    constructor: ObjectId,
    target: Identity,
    receiver: Option<Identity>,
}

#[derive(Default)]
pub(crate) struct Image {
    keys: BTreeSet<Key>,
    classes: BTreeMap<ObjectId, ClassConstructor>,
    owned_objects: BTreeSet<ObjectId>,
    closures: BTreeMap<ObjectId, Closure>,
    headers: BTreeMap<ObjectId, Object>,
    method_homes: BTreeMap<ObjectId, ObjectId>,
    arrow_receivers: BTreeMap<ObjectId, Option<Identity>>,
    prototypes: BTreeMap<ObjectId, ObjectId>,
    symbols: BTreeSet<DynamicSymbolId>,
    names: BTreeMap<(ObjectId, String), NameCell>,
    members: BTreeMap<ObjectId, ClassMember>,
    member_sites: BTreeMap<(ObjectId, u32), ObjectId>,
    fields: BTreeMap<(ObjectId, u32), FieldKey>,
    arrows: BTreeMap<ObjectId, ObjectId>,
    private_scopes: BTreeMap<ObjectId, PrivateClassScope>,
    private_methods: BTreeMap<(ObjectId, u32), ObjectId>,
    elements: BTreeMap<(LocalNode, ObjectId, u32), Element>,
    completed: BTreeSet<ObjectId>,
    plan_progress: BTreeMap<ObjectId, PlanCursor>,
    preceding_fields: BTreeMap<(ObjectId, u32), u32>,
    following_methods: BTreeMap<(ObjectId, u32), u32>,
    first_instance_method: BTreeMap<ObjectId, u32>,
    derived_scopes: BTreeMap<ObjectId, DerivedScope>,
}

fn unsupported(message: &'static str) -> StoreError {
    problem(StoreErrorKind::UnsupportedFormat, message)
}

fn insert<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V) -> Result<(), StoreError> {
    match map.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt("duplicate class relationship")),
    }
}

fn kind_of(declaration: &crate::compiler::PrivateDeclaration) -> PrivateSlot {
    if declaration.field.is_some() {
        PrivateSlot::Field(None)
    } else if declaration.method.is_some() {
        PrivateSlot::Method
    } else {
        PrivateSlot::Accessor
    }
}

impl Image {
    /// True means the class join owns the candidate record's graph edges.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        let Some(role) = classes::decode_point(key, record)? else {
            self.observe_support(key, record)?;
            return Ok(false);
        };
        let coordinate = match role {
            Role::Constructor { owner, class } => {
                if class.lifecycle != ClassLifecycle::Complete {
                    return Err(unsupported(
                        "unfinished class lifecycle needs a dedicated proof",
                    ));
                }
                if self.classes.contains_key(&owner)
                    || self.owned_objects.contains(&class.scope)
                    || self.owned_objects.contains(&class.prototype)
                {
                    return Err(corrupt("class constructor, prototype or scope is shared"));
                }
                self.classes.insert(owner, class);
                self.owned_objects.insert(class.scope);
                self.owned_objects.insert(class.prototype);
                Key::Constructor(owner)
            }
            Role::Member { owner, member } => {
                if self.members.contains_key(&owner)
                    || self
                        .member_sites
                        .contains_key(&(member.constructor, member.offset))
                {
                    return Err(corrupt("duplicate class member or site"));
                }
                self.members.insert(owner, member);
                self.member_sites
                    .insert((member.constructor, member.offset), owner);
                Key::Member(owner)
            }
            Role::Builder { .. }
            | Role::BuilderOwner { .. }
            | Role::Heritage { .. }
            | Role::HeritageOwner { .. } => {
                return Err(unsupported(
                    "parked class builder or heritage needs a dedicated proof",
                ));
            }
            Role::FieldKey {
                constructor,
                offset,
                key,
            } => {
                insert(&mut self.fields, (constructor, offset), key)?;
                Key::Field(constructor, offset)
            }
            Role::ElementArrow { owner, constructor } => {
                insert(&mut self.arrows, owner, constructor)?;
                Key::Arrow(owner)
            }
            Role::PrivateScope { scope, authority } => {
                insert(&mut self.private_scopes, scope, authority)?;
                Key::PrivateScope(scope)
            }
            Role::PrivateMethod {
                scope,
                offset,
                callable,
            } => {
                insert(&mut self.private_methods, (scope, offset), callable)?;
                Key::PrivateMethod(scope, offset)
            }
            Role::PrivateElement {
                receiver,
                scope,
                ordinal,
                element,
            } => {
                let node = receiver.into();
                insert(
                    &mut self.elements,
                    (node, scope, ordinal),
                    Element {
                        receiver,
                        slot: element,
                    },
                )?;
                Key::Element(node, scope, ordinal)
            }
        };
        self.keys.insert(coordinate);
        Ok(true)
    }

    fn observe_support(&mut self, key: &PointKey, record: &[u8]) -> Result<(), StoreError> {
        let address = key.key.as_slice();
        match key.space {
            Space::Heap if address.first() == Some(&1) => {
                if !matches!(
                    record.first(),
                    Some(
                        &crate::heap::async_from_sync::OBJECT_TAG
                            | &crate::heap::async_generators::HANDLER_TAG
                    )
                ) {
                    insert(
                        &mut self.headers,
                        ObjectId::read(&address[1..])?,
                        decode_admitted_object(record, PROFILE)?,
                    )?;
                }
            }
            Space::Heap if address.first() == Some(&property::STRING_PROPERTY_PREFIX) => {
                if let Some((owner, name)) = address[1..].split_at_checked(8) {
                    if name == b"\0p\0r\0o\0t\0o\0t\0y\0p\0e" {
                        let owner = ObjectId::read(owner)?;
                        if let OwnProperty::DataDescriptor {
                            value: Value::Object(prototype),
                            writable: false,
                            enumerable: false,
                            configurable: false,
                        } = OwnProperty::decode(record, PROFILE)?
                        {
                            insert(&mut self.prototypes, owner, prototype)?;
                        }
                    }
                }
            }
            Space::Execution => {
                if let Some(owner) = address.strip_prefix(crate::vm::closures::CLOSURE_PREFIX) {
                    insert(
                        &mut self.closures,
                        ObjectId::read(owner)?,
                        Closure::decode(record)?,
                    )?;
                } else if let Some(owner) = address.strip_prefix(method_home::METHOD_HOME_PREFIX) {
                    insert(
                        &mut self.method_homes,
                        ObjectId::read(owner)?,
                        method_home::decode_method_home(record)?,
                    )?;
                } else if address.starts_with(b"script-scope/") {
                    if let Some(closures::Role::ScopedBinding {
                        scope,
                        name,
                        mutable,
                        initialized,
                        value,
                    }) = closures::decode_point(key, record)?
                    {
                        insert(
                            &mut self.names,
                            (scope, name),
                            NameCell {
                                mutable,
                                initialized,
                                value,
                            },
                        )?;
                    }
                } else if address.starts_with(crate::vm::closures::ARROW_RECEIVER_PREFIX) {
                    if let Some(closures::Role::ArrowReceiver { owner, value }) =
                        closures::decode_point(key, record)?
                    {
                        insert(&mut self.arrow_receivers, owner, value)?;
                    }
                } else if address.starts_with(DERIVED_BINDING_PREFIX) {
                    let Some(closures::Role::DerivedReceiver {
                        scope,
                        constructor,
                        target,
                        receiver,
                    }) = closures::decode_point(key, record)?
                    else {
                        return Err(corrupt("missing derived receiver binding role"));
                    };
                    insert(
                        &mut self.derived_scopes,
                        scope,
                        DerivedScope {
                            constructor,
                            target,
                            receiver,
                        },
                    )?;
                    self.keys.insert(Key::DerivedScope(scope));
                } else if let Some(id) = address.strip_prefix(symbol::META) {
                    symbol::SymbolMeta::decode(record)?;
                    self.symbols.insert(DynamicSymbolId::read(id)?);
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.keys.range((start, Bound::Unbounded)).next().copied()
    }

    fn constructor_for(&self, key: Key) -> Result<ObjectId, StoreError> {
        Ok(match key {
            Key::Constructor(id) | Key::Field(id, _) => id,
            Key::DerivedScope(scope) => {
                self.derived_scopes
                    .get(&scope)
                    .ok_or_else(|| corrupt("missing derived receiver binding"))?
                    .constructor
            }
            Key::Member(id) => {
                self.members
                    .get(&id)
                    .ok_or_else(|| corrupt("missing class member"))?
                    .constructor
            }
            Key::Arrow(id) => *self
                .arrows
                .get(&id)
                .ok_or_else(|| corrupt("missing class arrow origin"))?,
            Key::PrivateScope(scope) | Key::PrivateMethod(scope, _) | Key::Element(_, scope, _) => {
                self.private_scopes
                    .get(&scope)
                    .ok_or_else(|| corrupt("missing private scope authority"))?
                    .constructor
            }
        })
    }

    pub(crate) fn required_code(&self, key: Key) -> Result<[u8; 32], StoreError> {
        Ok(self.closure(self.constructor_for(key)?)?.code)
    }

    fn closure(&self, owner: ObjectId) -> Result<&Closure, StoreError> {
        self.closures
            .get(&owner)
            .ok_or_else(|| corrupt("missing class callable Script closure"))
    }

    fn companion(&self, constructor: ObjectId) -> Result<ClassConstructor, StoreError> {
        self.classes
            .get(&constructor)
            .copied()
            .ok_or_else(|| corrupt("missing class constructor companion"))
    }

    fn check_code(&self, constructor: ObjectId, program: &ScriptProgram) -> Result<(), StoreError> {
        if program.profile() != PROFILE
            || program.identity() != Some(self.closure(constructor)?.code)
        {
            return Err(corrupt("wrong verified Code for class plan"));
        }
        Ok(())
    }

    fn plan<'a>(
        &self,
        class: ClassConstructor,
        program: &'a ScriptProgram,
    ) -> Result<(usize, &'a ClassElementPlan), StoreError> {
        let (opener, op) = program
            .class_site_at_offset(class.function, class.opener)
            .ok_or_else(|| corrupt("missing verified class opener"))?;
        if !matches!(op, Op::ClassBegin { .. } | Op::DerivedClassBegin { .. }) {
            return Err(corrupt("class opener has wrong Code role"));
        }
        let plan = program
            .class_element_plan(class.function, opener)
            .ok_or_else(|| corrupt("missing class Code plan"))?;
        Ok((opener, plan))
    }

    fn verify_constructor(
        &self,
        owner: ObjectId,
        authority: &authority::Image,
        program: &ScriptProgram,
    ) -> Result<Joined, StoreError> {
        let class = self.companion(owner)?;
        let closure = self.closure(owner)?;
        let (opener, plan) = self.plan(class, program)?;
        let (_, instruction) = program
            .class_site_at_offset(class.function, class.opener)
            .ok_or_else(|| corrupt("missing verified class opener"))?;
        let (constructor, binding, derived) = match instruction {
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
            _ => return Err(corrupt("class opener has wrong Code role")),
        };
        let grant = authority.require_grant(closure.compartment, closure.code)?;
        if *constructor != closure.function
            || program.source_digest() != Some(grant.source)
            || authority.require_compartment(closure.compartment)? != closure.global
            || !matches!(self.headers.get(&owner), Some(Object::ConstructibleClosure))
            || !matches!(self.headers.get(&class.scope), Some(Object::Ordinary))
            || !matches!(self.headers.get(&class.prototype), Some(Object::Ordinary))
            || self.prototypes.get(&owner) != Some(&class.prototype)
            || closure.scopes.last() != Some(&class.scope)
            || closure.scopes.iter().any(|scope| {
                *scope > class.scope
                    || !matches!(
                        self.headers.get(scope),
                        Some(Object::Ordinary | Object::DerivedScope)
                    )
            })
        {
            return Err(corrupt(
                "class constructor, realm, prototype or scope disagrees with Code site",
            ));
        }
        if let Some(binding) = binding {
            let wanted = NameCell {
                mutable: false,
                initialized: true,
                value: Some(Identity::Object(owner)),
            };
            if self.names.get(&(class.scope, binding.clone())) != Some(&wanted) {
                return Err(corrupt("missing or invalid immutable class name cell"));
            }
        }
        let role = program
            .functions()
            .get((closure.function - 1) as usize)
            .and_then(|function| function.class_role);
        let expected_home = match (role, derived) {
            (Some(ClassRole::ExplicitConstructor), false)
            | (Some(ClassRole::ExplicitDerivedConstructor), true) => Some(class.prototype),
            (Some(ClassRole::DefaultConstructor), false)
            | (Some(ClassRole::DefaultDerivedConstructor), true) => None,
            _ => return Err(corrupt("class constructor Code role disagrees with opener")),
        };
        if self.method_homes.get(&owner).copied() != expected_home {
            return Err(corrupt("wrong exact class constructor home"));
        }
        if self.private_scopes.contains_key(&class.scope) == plan.private_declarations.is_empty() {
            return Err(corrupt("private scope presence disagrees with class plan"));
        }
        let mut joined = Joined::links(Obj(owner), Obj(class.prototype), Some(Obj(class.scope)));
        joined.plan = Some(PlanCursor {
            artifact: closure.code,
            owner,
            opener,
            discovery: 0,
            declaration: 0,
            previous_fields: [None, None],
            previous_instance_method: None,
        });
        Ok(joined)
    }

    /// Check one expected Code coordinate, including absent points that have
    /// no observed key. Declaration quanta also index the per-receiver prefix
    /// constraints for later stamp checks.
    pub(crate) fn verify_plan_step(
        &mut self,
        mut cursor: PlanCursor,
        program: &ScriptProgram,
    ) -> Result<Option<PlanCursor>, StoreError> {
        if self.completed.contains(&cursor.owner)
            || self.plan_progress.get(&cursor.owner).map_or(
                cursor.discovery != 0 || cursor.declaration != 0,
                |expected| *expected != cursor,
            )
        {
            return Err(corrupt("stale class plan cursor"));
        }
        self.check_code(cursor.owner, program)?;
        let class = self.companion(cursor.owner)?;
        let (opener, plan) = self.plan(class, program)?;
        if opener != cursor.opener {
            return Err(corrupt("wrong class plan opener"));
        }
        if let Some(&index) = plan.discovery.get(cursor.discovery) {
            let offset = program
                .class_site_offset(class.function as usize, index)
                .ok_or_else(|| corrupt("missing class discovery Code coordinate"))?;
            let (_, op) = program
                .class_site_at_offset(class.function, offset)
                .ok_or_else(|| corrupt("missing class discovery instruction"))?;
            match op {
                Op::ClassMethod { .. } | Op::ClassPrivateMethod { .. } => {
                    if !self.member_sites.contains_key(&(cursor.owner, offset)) {
                        return Err(corrupt("missing class member at verified Code site"));
                    }
                    if matches!(op, Op::ClassPrivateMethod { .. })
                        && !self.private_methods.contains_key(&(class.scope, offset))
                    {
                        return Err(corrupt("missing private method at verified Code site"));
                    }
                }
                Op::ClassField {
                    is_static: false,
                    key: None,
                    ..
                } => {
                    if !self.fields.contains_key(&(cursor.owner, offset)) {
                        return Err(corrupt("missing instance computed field key"));
                    }
                }
                _ => {}
            }
            cursor.discovery += 1;
        } else if let Some(declaration) = plan.private_declarations.get(cursor.declaration) {
            let ordinal = u32::try_from(cursor.declaration)
                .map_err(|_| corrupt("private declaration ordinal overflow"))?;
            match kind_of(declaration) {
                PrivateSlot::Field(_) => {
                    let side = usize::from(declaration.is_static);
                    if let Some(previous) = cursor.previous_fields[side] {
                        self.preceding_fields
                            .insert((class.scope, ordinal), previous);
                    }
                    cursor.previous_fields[side] = Some(ordinal);
                }
                marker if declaration.is_static => {
                    if self
                        .elements
                        .get(&(Obj(cursor.owner), class.scope, ordinal))
                        .map(|record| record.slot)
                        != Some(marker)
                    {
                        return Err(corrupt("missing exact private static marker"));
                    }
                }
                _ => {
                    if let Some(previous) = cursor.previous_instance_method {
                        self.following_methods
                            .insert((class.scope, previous), ordinal);
                    } else {
                        self.first_instance_method.insert(class.scope, ordinal);
                    }
                    cursor.previous_instance_method = Some(ordinal);
                }
            }
            cursor.declaration += 1;
        } else {
            self.completed.insert(cursor.owner);
            self.plan_progress.remove(&cursor.owner);
            return Ok(None);
        }
        self.plan_progress.insert(cursor.owner, cursor);
        Ok(Some(cursor))
    }

    pub(crate) fn verify(
        &self,
        key: Key,
        authority: &authority::Image,
        program: &ScriptProgram,
    ) -> Result<Joined, StoreError> {
        let constructor = self.constructor_for(key)?;
        self.check_code(constructor, program)?;
        if key == Key::Constructor(constructor) {
            return self.verify_constructor(constructor, authority, program);
        }
        if !self.completed.contains(&constructor) {
            return Err(corrupt("class plan verification is unfinished"));
        }
        let class = self.companion(constructor)?;
        let (opener, plan) = self.plan(class, program)?;
        match key {
            Key::Constructor(_) => unreachable!("matched above"),
            Key::DerivedScope(scope) => {
                self.check_derived_scope(scope, constructor, authority, program)?;
                Ok(Joined::default())
            }
            Key::Member(owner) => {
                self.check_member(owner, constructor, class, program)?;
                Ok(Joined::links(Obj(owner), Obj(constructor), None))
            }
            Key::Arrow(owner) => {
                self.check_arrow(owner, constructor, class, program)?;
                Ok(Joined::links(Obj(owner), Obj(constructor), None))
            }
            Key::Field(_, offset) => {
                let key = self
                    .fields
                    .get(&(constructor, offset))
                    .ok_or_else(|| corrupt("missing computed class field"))?;
                let (index, op) = program
                    .class_site_at_offset(class.function, offset)
                    .ok_or_else(|| corrupt("wrong Code site for computed class field"))?;
                if program.class_element_owner(class.function, index) != Some(opener)
                    || !matches!(
                        op,
                        Op::ClassField {
                            is_static: false,
                            key: None,
                            ..
                        }
                    )
                {
                    return Err(corrupt(
                        "field key is not a surviving instance computed field",
                    ));
                }
                match key {
                    FieldKey::String(_) => Ok(Joined::default()),
                    FieldKey::Symbol(symbol) => {
                        self.check_identity(*symbol, authority)?;
                        Ok(Joined::links(Obj(constructor), (*symbol).into(), None))
                    }
                }
            }
            Key::PrivateScope(scope) => {
                self.check_private_scope(scope, constructor, class, plan)?;
                Ok(Joined::links(Obj(scope), Obj(constructor), None))
            }
            Key::PrivateMethod(scope, offset) => {
                self.check_private_scope(scope, constructor, class, plan)?;
                let callable = *self
                    .private_methods
                    .get(&(scope, offset))
                    .ok_or_else(|| corrupt("missing private class method"))?;
                if self.members.get(&callable)
                    != Some(&ClassMember {
                        constructor,
                        offset,
                    })
                {
                    return Err(corrupt(
                        "private method points to another class member site",
                    ));
                }
                self.check_member(callable, constructor, class, program)?;
                Ok(Joined::links(Obj(scope), Obj(callable), None))
            }
            Key::Element(receiver, scope, ordinal) => {
                self.check_private_scope(scope, constructor, class, plan)?;
                self.check_element(receiver, scope, ordinal, constructor, plan, authority)
            }
        }
    }

    fn check_private_scope(
        &self,
        scope: ObjectId,
        owner: ObjectId,
        class: ClassConstructor,
        plan: &ClassElementPlan,
    ) -> Result<(), StoreError> {
        if plan.private_declarations.is_empty()
            || scope != class.scope
            || self.private_scopes.get(&scope)
                != Some(&PrivateClassScope {
                    constructor: owner,
                    abandonment: PrivateClassScope::ACTIVE,
                })
        {
            return Err(corrupt("private scope does not match complete class plan"));
        }
        Ok(())
    }

    fn check_member(
        &self,
        owner: ObjectId,
        constructor: ObjectId,
        class: ClassConstructor,
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        let member = self
            .members
            .get(&owner)
            .ok_or_else(|| corrupt("missing class member companion"))?;
        let closure = self.closure(owner)?;
        let defining = self.closure(constructor)?;
        let (index, op) = program
            .class_site_at_offset(class.function, member.offset)
            .ok_or_else(|| corrupt("missing verified class member site"))?;
        let (Op::ClassMethod {
            function,
            is_static,
            ..
        }
        | Op::ClassPrivateMethod {
            function,
            is_static,
            ..
        }) = op
        else {
            return Err(corrupt("class member site is not a method"));
        };
        let opener = program
            .class_method_owner(class.function as usize, index)
            .and_then(|index| program.class_site_offset(class.function as usize, index));
        let home = if *is_static {
            constructor
        } else {
            class.prototype
        };
        if member.constructor != constructor
            || opener != Some(class.opener)
            || closure.function != *function
            || !Self::same_realm(closure, defining)
            || closure.scopes != defining.scopes
            || !matches!(self.headers.get(&owner), Some(Object::MethodFunction))
            || self.method_homes.get(&owner) != Some(&home)
        {
            return Err(corrupt(
                "class member does not match verified site, home or captures",
            ));
        }
        let private = self.private_methods.get(&(class.scope, member.offset));
        if matches!(op, Op::ClassPrivateMethod { .. }) {
            if private != Some(&owner) {
                return Err(corrupt("missing exact private method backlink"));
            }
        } else if private.is_some() {
            return Err(corrupt("private backlink points to a public method"));
        }
        Ok(())
    }

    fn same_realm(one: &Closure, two: &Closure) -> bool {
        one.code == two.code && one.compartment == two.compartment && one.global == two.global
    }

    fn check_arrow(
        &self,
        owner: ObjectId,
        constructor: ObjectId,
        class: ClassConstructor,
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        let closure = self.closure(owner)?;
        let defining = self.closure(constructor)?;
        let site = program
            .class_arrow_home(closure.function)
            .ok_or_else(|| corrupt("missing exact synthetic class arrow site"))?;
        let home = if site.is_static {
            constructor
        } else {
            class.prototype
        };
        let receiver = self.arrow_receivers.get(&owner).copied().flatten();
        let valid_receiver = if site.is_static {
            receiver == Some(Identity::Object(constructor))
        } else {
            matches!(
                receiver,
                Some(Identity::Object(_) | Identity::Intrinsic(_) | Identity::ByteOut { .. })
            )
        };
        if site.owner != class.function
            || program.class_site_offset(site.owner as usize, site.opener) != Some(class.opener)
            || !Self::same_realm(closure, defining)
            || !closure.scopes.starts_with(&defining.scopes)
            || self.method_homes.get(&owner) != Some(&home)
            || !valid_receiver
        {
            return Err(corrupt(
                "synthetic class arrow does not match its defining class site",
            ));
        }
        Ok(())
    }

    fn check_element(
        &self,
        receiver: LocalNode,
        scope: ObjectId,
        ordinal: u32,
        owner: ObjectId,
        plan: &ClassElementPlan,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        let record = *self
            .elements
            .get(&(receiver, scope, ordinal))
            .ok_or_else(|| corrupt("missing private element stamp"))?;
        let declaration = plan
            .private_declarations
            .get(ordinal as usize)
            .ok_or_else(|| corrupt("private element ordinal has no declaration"))?;
        if declaration.is_static && receiver != Obj(owner) {
            return Err(corrupt("private static element has wrong receiver"));
        }
        if core::mem::discriminant(&record.slot) != core::mem::discriminant(&kind_of(declaration)) {
            return Err(corrupt(
                "private element tag disagrees with Code declaration",
            ));
        }
        self.check_identity(record.receiver, authority)?;
        if !declaration.is_static {
            for required in [
                self.first_instance_method.get(&scope),
                self.following_methods.get(&(scope, ordinal)),
            ]
            .into_iter()
            .flatten()
            {
                if !self.elements.contains_key(&(receiver, scope, *required)) {
                    return Err(corrupt("incomplete private instance method stamps"));
                }
            }
        }
        let field = if let PrivateSlot::Field(value) = record.slot {
            if let Some(previous) = self.preceding_fields.get(&(scope, ordinal)) {
                if !self.elements.contains_key(&(receiver, scope, *previous)) {
                    return Err(corrupt(
                        "private field stamps are not an installation prefix",
                    ));
                }
            }
            if let Some(value) = value {
                self.check_identity(value, authority)?;
            }
            value
        } else {
            None
        };
        Ok(Joined::links(receiver, Obj(scope), field.map(Into::into)))
    }

    fn check_identity(
        &self,
        identity: Identity,
        authority: &authority::Image,
    ) -> Result<(), StoreError> {
        match identity {
            Identity::Object(id)
                if self
                    .headers
                    .get(&id)
                    .is_none_or(|header| matches!(header, Object::DerivedScope)) =>
            {
                return Err(corrupt("missing or internal private object identity"));
            }
            Identity::DynamicSymbol(id) if !self.symbols.contains(&id) => {
                return Err(corrupt("missing dynamic Symbol metadata for class role"));
            }
            Identity::ByteOut {
                authority: id,
                operation,
            } => {
                authority.require_endowment(id, operation)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn require_explicit_derived_constructor(
        &self,
        constructor: ObjectId,
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        self.require_completed(constructor)?;
        self.check_code(constructor, program)?;
        let closure = self.closure(constructor)?;
        let role = program
            .functions()
            .get((closure.function - 1) as usize)
            .and_then(|function| function.class_role);
        if role != Some(ClassRole::ExplicitDerivedConstructor) {
            return Err(corrupt(
                "derived receiver binding needs an explicit derived constructor",
            ));
        }
        Ok(())
    }

    fn check_derived_scope(
        &self,
        scope: ObjectId,
        constructor: ObjectId,
        authority: &authority::Image,
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        self.require_explicit_derived_constructor(constructor, program)?;
        authority.require_object(scope)?;
        authority.require_object(constructor)?;
        if scope <= constructor || !matches!(self.headers.get(&scope), Some(Object::DerivedScope)) {
            return Err(corrupt("invalid derived receiver activation scope"));
        }
        let binding = self
            .derived_scopes
            .get(&scope)
            .ok_or_else(|| corrupt("missing derived receiver binding"))?;
        // Constructibility and terminal authority are checked by the
        // closure join. Both saved Values also need issued endpoints.
        for identity in std::iter::once(binding.target).chain(binding.receiver) {
            self.check_identity(identity, authority)?;
            if let Identity::Object(id) | Identity::ByteOut { authority: id, .. } = identity {
                authority.require_object(id)?;
            }
        }
        Ok(())
    }

    /// Discharge closure-side obligations against joined complete classes.
    /// Capture and prefix checks are limited by the closure codec's 256 slots.
    pub(crate) fn verify_closure_obligations(
        &self,
        site: CodeSite,
        pending: SiteObligations,
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        let closure = self.closure(site.owner)?;
        if closure.code != site.artifact
            || closure.function != site.function
            || closure.compartment != site.home
            || closure.global != site.global
            || program.identity() != Some(site.artifact)
            || program.profile() != PROFILE
        {
            return Err(corrupt("wrong verified Code for closure class obligation"));
        }
        if let Some(constructor) = pending.derived_constructor {
            self.require_explicit_derived_constructor(constructor, program)?;
        }
        match pending.class_role {
            Some(ClassRole::Member) => {
                let owner = self.constructor_for(Key::Member(site.owner))?;
                self.require_completed(owner)?;
                self.check_member(site.owner, owner, self.companion(owner)?, program)?;
            }
            Some(
                ClassRole::ExplicitConstructor
                | ClassRole::DefaultConstructor
                | ClassRole::ExplicitDerivedConstructor
                | ClassRole::DefaultDerivedConstructor,
            ) => {
                self.require_completed(site.owner)?;
            }
            Some(_) => return Err(unsupported("unverified internal class closure")),
            None => {}
        }
        if pending.synthetic_home {
            let owner = self.constructor_for(Key::Arrow(site.owner))?;
            self.require_completed(owner)?;
            self.check_arrow(site.owner, owner, self.companion(owner)?, program)?;
        }
        if pending.private_captures {
            if program.private_capture_count(site.function) != Some(closure.scopes.len()) {
                return Err(corrupt(
                    "private capture extent disagrees with verified closure",
                ));
            }
            for capture in program.private_captures(site.function) {
                let scope = *closure
                    .scopes
                    .get(capture.position)
                    .ok_or_else(|| corrupt("missing private closure capture"))?;
                let constructor = self.constructor_for(Key::PrivateScope(scope))?;
                self.require_completed(constructor)?;
                let class = self.companion(constructor)?;
                let defining = self.closure(constructor)?;
                if !Self::same_realm(closure, defining)
                    || class.scope != scope
                    || class.function != capture.owner.entry
                    || program.class_site_offset(capture.owner.entry as usize, capture.owner.opener)
                        != Some(class.opener)
                    || closure.scopes.get(..=capture.position) != Some(defining.scopes.as_slice())
                {
                    return Err(corrupt(
                        "private lexical capture has the wrong declaring Code site",
                    ));
                }
            }
        }
        Ok(())
    }

    fn require_completed(&self, owner: ObjectId) -> Result<(), StoreError> {
        if !self.completed.contains(&owner) {
            return Err(corrupt("class plan verification is unfinished"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
