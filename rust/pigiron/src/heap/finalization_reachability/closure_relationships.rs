//! Indexed profile-68 callable and lexical binding joins. Code/site and class
//! obligations belong to the same source projection as these local checks.

use core::ops::Bound;
use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    rc::Rc,
};

use super::{authority, closures, references::LocalNode, Identity, RegistrationProfile, PROFILE};
use crate::{
    compiler::{ClassRole, ScriptProgram},
    heap::{
        arrow_new_target::is_manifest_constructor, bound_function::BoundArguments, classes,
        compartment, corrupt, decode_admitted_object, promise, promise_finally, property, Native,
        Object, ObjectId,
    },
    store::{PointKey, Space, StoreError},
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Callable(ObjectId),
    Scope(ObjectId, u32),
    Binding(ObjectId, Rc<str>),
    BoundArgument(ObjectId, u32),
    DerivedScope(ObjectId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CodeSite {
    pub(crate) owner: ObjectId,
    pub(crate) artifact: [u8; 32],
    pub(crate) function: u32,
    pub(crate) home: u64,
    pub(crate) global: ObjectId,
    source: [u8; 32],
}

/// One link into the verifier's shared creation path. This never holds an
/// iterator into the Code cache or clones the declaration list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Capture {
    pub(crate) site: CodeSite,
    link: usize,
    declaration: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SiteObligations {
    pub(crate) class_role: Option<ClassRole>,
    pub(crate) private_captures: bool,
    pub(crate) synthetic_home: bool,
    /// Exact owner selected by the arrow's verified activation binding.
    pub(crate) derived_constructor: Option<ObjectId>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Joined {
    pub(crate) site: Option<CodeSite>,
    edges: [Option<(LocalNode, LocalNode)>; 7],
}

impl Joined {
    fn values(owner: ObjectId, values: [Option<Identity>; 2]) -> Self {
        let mut joined = Self::default();
        for (slot, value) in joined.edges.iter_mut().zip(values) {
            *slot = value.map(|value| (LocalNode::Object(owner), value.into()));
        }
        joined
    }

    pub(crate) fn edges(self) -> impl Iterator<Item = (LocalNode, LocalNode)> {
        self.edges.into_iter().flatten()
    }
}

#[derive(Clone, Copy)]
struct Closure {
    artifact: [u8; 32],
    function: u32,
    home: u64,
    global: ObjectId,
    scope_count: u32,
}

#[derive(Default)]
struct Callable {
    closure: Option<Closure>,
    method_home: Option<ObjectId>,
    arrow_receiver: Option<Option<Identity>>,
    arrow_target: Option<Option<Identity>>,
    derived_arrow: Option<ObjectId>,
    bound: Option<BoundArguments>,
    bound_target: Option<Identity>,
    bound_receiver: Option<Option<Identity>>,
    bound_extent: ArgumentExtent,
}

#[derive(Default)]
struct ArgumentExtent {
    count: u32,
    end: u32,
    bytes: u64,
}

#[derive(Clone, Copy)]
struct Binding {
    mutable: bool,
    initialized: bool,
    value: Option<Identity>,
}

#[derive(Clone, Copy)]
struct Derived {
    constructor: ObjectId,
    target: Identity,
    receiver: Option<Identity>,
}

#[derive(Default)]
pub(crate) struct Image {
    profile: RegistrationProfile,
    keys: BTreeSet<Key>,
    headers: BTreeMap<ObjectId, Object>,
    callable: BTreeMap<ObjectId, Callable>,
    scopes: BTreeMap<(ObjectId, u32), ObjectId>,
    bindings: BTreeMap<ObjectId, BTreeMap<Rc<str>, Binding>>,
    arguments: BTreeMap<(ObjectId, u32), Option<Identity>>,
    derived: BTreeMap<ObjectId, Derived>,
    derived_constructors: BTreeSet<ObjectId>,
    excluded_callables: BTreeSet<ObjectId>,
    compartment_constructors: BTreeSet<ObjectId>,
    prototypes: BTreeSet<ObjectId>,
    class_constructors: BTreeSet<ObjectId>,
    class_members: BTreeSet<ObjectId>,
    class_arrows: BTreeSet<ObjectId>,
}

fn insert<K: Ord, V>(index: &mut BTreeMap<K, V>, key: K, value: V) -> Result<(), StoreError> {
    match index.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt("duplicate closure relationship point")),
    }
}

fn put<T>(slot: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt("duplicate closure companion"));
    }
    *slot = Some(value);
    Ok(())
}

impl Image {
    pub(crate) fn for_profile(profile: RegistrationProfile) -> Self {
        Self {
            profile,
            ..Self::default()
        }
    }

    /// Stage a local role. Supporting headers and other family's markers are
    /// indexed for verification while their original classifier owns them.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if self.observe_support(key, record)? {
            return Ok(false);
        }
        let Some(role) = closures::decode_point(key, record)? else {
            return Ok(false);
        };
        use closures::Role;
        let point = match role {
            Role::Closure {
                owner,
                artifact,
                function,
                compartment,
                global,
                scopes,
            } => {
                let group = self.callable.entry(owner).or_default();
                let scope_count = u32::try_from(scopes.len())
                    .map_err(|_| corrupt("oversized closure scope inventory"))?;
                put(
                    &mut group.closure,
                    Closure {
                        artifact,
                        function,
                        home: compartment,
                        global,
                        scope_count,
                    },
                )?;
                for (index, scope) in (0..scope_count).zip(scopes) {
                    self.scopes.insert((owner, index), scope);
                    self.keys.insert(Key::Scope(owner, index));
                }
                Key::Callable(owner)
            }
            Role::ScopedBinding {
                scope,
                name,
                mutable,
                initialized,
                value,
            } => {
                let name: Rc<str> = name.into();
                insert(
                    self.bindings.entry(scope).or_default(),
                    Rc::clone(&name),
                    Binding {
                        mutable,
                        initialized,
                        value,
                    },
                )?;
                Key::Binding(scope, name)
            }
            Role::MethodHome { owner, home } => {
                put(
                    &mut self.callable.entry(owner).or_default().method_home,
                    home,
                )?;
                Key::Callable(owner)
            }
            Role::ArrowReceiver { owner, value } => {
                put(
                    &mut self.callable.entry(owner).or_default().arrow_receiver,
                    value,
                )?;
                Key::Callable(owner)
            }
            Role::ArrowNewTarget { owner, target } => {
                put(
                    &mut self.callable.entry(owner).or_default().arrow_target,
                    target,
                )?;
                Key::Callable(owner)
            }
            Role::DerivedArrow { owner, scope } => {
                put(
                    &mut self.callable.entry(owner).or_default().derived_arrow,
                    scope,
                )?;
                Key::Callable(owner)
            }
            Role::DerivedReceiver {
                scope,
                constructor,
                target,
                receiver,
            } => {
                insert(
                    &mut self.derived,
                    scope,
                    Derived {
                        constructor,
                        target,
                        receiver,
                    },
                )?;
                self.derived_constructors.insert(constructor);
                Key::DerivedScope(scope)
            }
            Role::BoundHeader { owner, arguments } => {
                put(
                    &mut self.callable.entry(owner).or_default().bound,
                    arguments,
                )?;
                Key::Callable(owner)
            }
            Role::BoundTarget { owner, target } => {
                put(
                    &mut self.callable.entry(owner).or_default().bound_target,
                    target,
                )?;
                Key::Callable(owner)
            }
            Role::BoundReceiver { owner, value } => {
                put(
                    &mut self.callable.entry(owner).or_default().bound_receiver,
                    value,
                )?;
                Key::Callable(owner)
            }
            Role::BoundArgument {
                owner,
                index,
                width,
                value,
            } => {
                insert(&mut self.arguments, (owner, index), value)?;
                let extent = &mut self.callable.entry(owner).or_default().bound_extent;
                // The unique locally bounded indices bound count and bytes.
                extent.count += 1;
                extent.end = extent.end.max(index + 1);
                extent.bytes += width as u64;
                self.keys.insert(Key::Callable(owner));
                Key::BoundArgument(owner, index)
            }
        };
        self.keys.insert(point);
        Ok(true)
    }

    fn observe_support(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if key.space == Space::Heap {
            if let [1, owner @ ..] = key.key.as_slice() {
                // These scheduler-private header tags use different codecs.
                if matches!(
                    record.first(),
                    Some(
                        &crate::heap::async_from_sync::OBJECT_TAG
                            | &crate::heap::async_generators::HANDLER_TAG
                    )
                ) {
                    return Ok(false);
                }
                let owner = ObjectId::read(owner)?;
                let brand = decode_admitted_object(record, PROFILE)?;
                insert(&mut self.headers, owner, brand)?;
                match brand {
                    Object::MethodFunction
                    | Object::ConstructibleClosure
                    | Object::BoundFunction { .. } => {
                        self.keys.insert(Key::Callable(owner));
                    }
                    Object::DerivedScope => {
                        self.keys.insert(Key::DerivedScope(owner));
                    }
                    _ => (),
                }
                return Ok(true);
            }
            for (prefix, set) in [
                (property::PROTOTYPE_PREFIX, &mut self.prototypes),
                (compartment::CONSTRUCTOR, &mut self.compartment_constructors),
            ] {
                if key.key.first() == Some(&prefix) {
                    set.insert(ObjectId::read(&key.key[1..])?);
                    return Ok(true);
                }
            }
        }
        if key.space == Space::Execution {
            for (prefix, set) in [
                (
                    classes::CLASS_CONSTRUCTOR_PREFIX,
                    &mut self.class_constructors,
                ),
                (classes::CLASS_MEMBER_PREFIX, &mut self.class_members),
                (classes::CLASS_ELEMENT_ARROW_PREFIX, &mut self.class_arrows),
                (promise::RESOLVER_PREFIX, &mut self.excluded_callables),
            ] {
                if let Some(owner) = key.key.strip_prefix(prefix) {
                    set.insert(ObjectId::read(owner)?);
                    return Ok(true);
                }
            }
            for prefix in [
                b"script-promise-executor/".as_slice(),
                b"script-promise-all-element/",
                promise_finally::KEY_PREFIX,
            ] {
                if let Some(owner) = key.key.strip_prefix(prefix) {
                    self.excluded_callables.insert(ObjectId::read(owner)?);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(crate) fn next_key(&self, after: Option<&Key>) -> Option<Key> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.keys
            .range::<Key, _>((start, Bound::Unbounded))
            .next()
            .cloned()
    }

    pub(crate) fn verify(
        &self,
        key: &Key,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        match key {
            Key::Callable(owner) => self.verify_callable(*owner, authority),
            Key::Scope(owner, index) => {
                let Some(&scope) = self.scopes.get(&(*owner, *index)) else {
                    return Err(corrupt("missing exact closure scope position"));
                };
                self.require_scope(scope)?;
                if let Some(derived_scope) =
                    self.callable.get(owner).and_then(|role| role.derived_arrow)
                {
                    let (binding, constructor) = self.derived_constructor(derived_scope)?;
                    let expected = match index.cmp(&constructor.scope_count) {
                        core::cmp::Ordering::Less => {
                            Some(*self.scopes.get(&(binding.constructor, *index)).ok_or_else(
                                || corrupt("missing derived constructor scope position"),
                            )?)
                        }
                        core::cmp::Ordering::Equal => Some(derived_scope),
                        core::cmp::Ordering::Greater => None,
                    };
                    if expected.is_some_and(|expected| scope != expected) {
                        return Err(corrupt(
                            "derived arrow capture prefix disagrees with constructor",
                        ));
                    }
                }
                Ok(Joined::values(
                    *owner,
                    [Some(Identity::Object(scope)), None],
                ))
            }
            Key::Binding(scope, name) => {
                self.require_scope(*scope)?;
                let binding = self
                    .bindings
                    .get(scope)
                    .and_then(|bindings| bindings.get(name))
                    .ok_or_else(|| corrupt("missing exact scoped binding"))?;
                self.check_identity(binding.value, authority)?;
                Ok(Joined::values(*scope, [binding.value, None]))
            }
            Key::BoundArgument(owner, index) => {
                let group = self
                    .callable
                    .get(owner)
                    .ok_or_else(|| corrupt("missing bound argument owner"))?;
                if !matches!(self.headers.get(owner), Some(Object::BoundFunction { .. }))
                    || group.bound.is_none_or(|extent| *index >= extent.count)
                {
                    return Err(corrupt("bound argument outside owner extent"));
                }
                let value = *self
                    .arguments
                    .get(&(*owner, *index))
                    .ok_or_else(|| corrupt("missing bound argument"))?;
                self.check_identity(value, authority)?;
                Ok(Joined::values(*owner, [value, None]))
            }
            Key::DerivedScope(scope) => {
                if !matches!(self.headers.get(scope), Some(Object::DerivedScope)) {
                    return Err(corrupt("invalid derived receiver scope brand"));
                }
                let (derived, _) = self.derived_constructor(*scope)?;
                if !matches!(
                    self.headers.get(&derived.constructor),
                    Some(Object::ConstructibleClosure)
                ) || !self.class_constructors.contains(&derived.constructor)
                    || !self.is_derived_target(derived.target, authority)?
                {
                    return Err(corrupt("invalid derived receiver constructor or target"));
                }
                self.check_identity(derived.receiver, authority)?;
                let mut joined = Joined::values(*scope, [Some(derived.target), derived.receiver]);
                joined.edges[2] = Some((
                    LocalNode::Object(*scope),
                    LocalNode::Object(derived.constructor),
                ));
                Ok(joined)
            }
        }
    }

    fn check_identity(
        &self,
        value: Option<Identity>,
        authority: &authority::Image,
    ) -> Result<(), StoreError> {
        match value {
            Some(Identity::Object(id)) if !self.headers.contains_key(&id) => {
                return Err(corrupt("missing callable capture object"));
            }
            Some(Identity::ByteOut {
                authority: id,
                operation,
            }) => {
                authority.require_endowment(id, operation)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn require_scope(&self, id: ObjectId) -> Result<(), StoreError> {
        let valid = match self.headers.get(&id) {
            Some(Object::Ordinary) => true,
            Some(Object::DerivedScope) => self.derived.contains_key(&id),
            _ => false,
        };
        if !valid {
            return Err(corrupt("lexical scope is missing or has a wrong brand"));
        }
        Ok(())
    }

    fn derived_constructor(&self, scope: ObjectId) -> Result<(Derived, Closure), StoreError> {
        let binding = *self
            .derived
            .get(&scope)
            .ok_or_else(|| corrupt("missing derived receiver binding"))?;
        let constructor = self
            .callable
            .get(&binding.constructor)
            .and_then(|role| role.closure)
            .ok_or_else(|| corrupt("missing derived receiver constructor closure"))?;
        Ok((binding, constructor))
    }

    // Match authenticate_derived_new_target without loading arguments or
    // invoking a proxy trap. The exhaustive callable and class joins verify
    // each companion, terminal Code grant and constructor plan separately.
    fn is_derived_target(
        &self,
        mut target: Identity,
        authority: &authority::Image,
    ) -> Result<bool, StoreError> {
        for _ in 0..crate::vm::MAX_CALL_DEPTH {
            let Identity::Object(id) = target else {
                return self.is_constructor(target, authority);
            };
            if !matches!(
                self.headers.get(&id),
                Some(Object::BoundFunction {
                    constructible: true
                })
            ) {
                return self.is_constructor(target, authority);
            }
            target = self
                .callable
                .get(&id)
                .and_then(|captures| captures.bound_target)
                .ok_or_else(|| corrupt("missing bound derived target"))?;
        }
        Ok(false)
    }

    fn is_constructor(
        &self,
        target: Identity,
        authority: &authority::Image,
    ) -> Result<bool, StoreError> {
        self.check_identity(Some(target), authority)?;
        Ok(match target {
            Identity::Object(id) => match self.headers.get(&id) {
                Some(
                    Object::ConstructibleClosure
                    | Object::BoundFunction {
                        constructible: true,
                    },
                ) => true,
                Some(Object::Function) => self.compartment_constructors.contains(&id),
                Some(Object::Proxy(kind)) => kind.is_constructible(),
                _ => false,
            },
            Identity::Intrinsic(name) => {
                is_manifest_constructor(Native::from_manifest_id(name), PROFILE)
            }
            _ => false,
        })
    }

    fn is_callable(
        &self,
        target: Identity,
        authority: &authority::Image,
    ) -> Result<bool, StoreError> {
        self.check_identity(Some(target), authority)?;
        Ok(match target {
            Identity::Object(id) => self
                .headers
                .get(&id)
                .is_some_and(|object| object.is_callable()),
            Identity::Intrinsic(name) => Native::from_manifest_id(name).is_callable(PROFILE),
            Identity::ByteOut { .. } => true,
            _ => false,
        })
    }

    fn verify_callable(
        &self,
        owner: ObjectId,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        let group = self
            .callable
            .get(&owner)
            .ok_or_else(|| corrupt("missing callable companion"))?;
        if self.excluded_callables.contains(&owner)
            || self.compartment_constructors.contains(&owner)
        {
            return Err(corrupt(
                "conflicting callable role for closure or bound function",
            ));
        }
        match self.headers.get(&owner) {
            Some(Object::Function | Object::ConstructibleClosure | Object::MethodFunction) => {
                self.verify_closure(owner, group, authority)
            }
            Some(Object::BoundFunction { constructible }) => {
                self.verify_bound(owner, group, *constructible, authority)
            }
            _ => Err(corrupt("invalid owner brand for callable companion")),
        }
    }

    fn verify_closure(
        &self,
        owner: ObjectId,
        group: &Callable,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        let closure = group
            .closure
            .ok_or_else(|| corrupt("missing Script closure record"))?;
        if group.bound.is_some()
            || group.bound_target.is_some()
            || group.bound_receiver.is_some()
            || group.bound_extent.count != 0
        {
            return Err(corrupt("bound companion on ordinary Script closure"));
        }
        if authority.require_compartment(closure.home)? != closure.global {
            return Err(corrupt("closure global disagrees with its registered home"));
        }
        let granted = authority.require_grant(closure.home, closure.artifact)?;
        if closure.function == 0 || closure.function as usize > granted.functions {
            return Err(corrupt("closure function coordinate outside Code artifact"));
        }
        let from = LocalNode::Object(owner);
        let mut joined = Joined {
            site: Some(CodeSite {
                owner,
                artifact: closure.artifact,
                function: closure.function,
                home: closure.home,
                global: closure.global,
                source: granted.source,
            }),
            edges: [
                Some((from, LocalNode::Artifact(closure.artifact))),
                Some((from, LocalNode::Compartment(closure.home))),
                Some((from, LocalNode::Object(closure.global))),
                None,
                None,
                None,
                None,
            ],
        };
        if let Some(home) = group.method_home {
            if !matches!(
                self.headers.get(&home),
                Some(Object::Ordinary | Object::ConstructibleClosure)
            ) {
                return Err(corrupt("missing or invalid method home object"));
            }
            joined.edges[3] = Some((from, LocalNode::Object(home)));
        }
        if let Some(value) = group.arrow_receiver.flatten() {
            self.check_identity(Some(value), authority)?;
            joined.edges[4] = Some((from, value.into()));
        }
        if let Some(target) = group.arrow_target.flatten() {
            if !self.is_constructor(target, authority)? {
                return Err(corrupt("invalid captured lexical new.target constructor"));
            }
            joined.edges[5] = Some((from, target.into()));
        }
        if let Some(scope) = group.derived_arrow {
            if !matches!(self.headers.get(&scope), Some(Object::DerivedScope))
                || !self.derived.contains_key(&scope)
            {
                return Err(corrupt("missing derived lexical receiver scope"));
            }
            joined.edges[6] = Some((from, LocalNode::Object(scope)));
        }
        Ok(joined)
    }

    fn verify_bound(
        &self,
        owner: ObjectId,
        group: &Callable,
        constructible: bool,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        if group.closure.is_some()
            || group.method_home.is_some()
            || group.arrow_receiver.is_some()
            || group.arrow_target.is_some()
            || group.derived_arrow.is_some()
        {
            return Err(corrupt("Script closure companion on a bound function"));
        }
        let (Some(arguments), Some(target), Some(receiver)) =
            (group.bound, group.bound_target, group.bound_receiver)
        else {
            return Err(corrupt(
                "missing bound function capture, header, or receiver",
            ));
        };
        let extent = &group.bound_extent;
        if extent.count != arguments.count
            || extent.end != arguments.count
            || extent.bytes != u64::from(arguments.bytes)
        {
            return Err(corrupt(
                "bound argument extent or byte count disagrees with header",
            ));
        }
        if !self.prototypes.contains(&owner) {
            return Err(corrupt("missing bound function prototype override"));
        }
        if !self.is_callable(target, authority)?
            || self.is_constructor(target, authority)? != constructible
        {
            return Err(corrupt(
                "bound target callability or constructor brand disagrees",
            ));
        }
        self.check_identity(receiver, authority)?;
        Ok(Joined::values(owner, [Some(target), receiver]))
    }

    fn check_code(&self, site: CodeSite, program: &ScriptProgram) -> Result<(), StoreError> {
        if program.profile() != self.profile.script()
            || program.identity() != Some(site.artifact)
            || program.source_digest() != Some(site.source)
        {
            return Err(corrupt("wrong verified Code for closure site"));
        }
        Ok(())
    }

    /// Start only after verify_site bound this program and entry to the closure.
    pub(crate) fn captured_scopes(
        &self,
        site: CodeSite,
        program: &ScriptProgram,
    ) -> Result<Option<Capture>, StoreError> {
        self.check_code(site, program)?;
        let closure = self
            .callable
            .get(&site.owner)
            .and_then(|group| group.closure)
            .ok_or_else(|| corrupt("missing capture owner"))?;
        let count = closure.scope_count as usize;
        let head = program.capture_path_head(site.function);
        if program.private_capture_count(site.function) != Some(count)
            || head.is_some() != (count != 0)
        {
            return Err(corrupt("captured scope count disagrees with creation site"));
        }
        Ok(head.map(|link| Capture {
            site,
            link,
            declaration: 0,
        }))
    }

    pub(crate) fn check_capture(
        &self,
        cursor: Capture,
        program: &ScriptProgram,
    ) -> Result<Option<Capture>, StoreError> {
        self.check_code(cursor.site, program)?;
        let (parent, position, declarations) = program
            .capture_path_link(cursor.link)
            .ok_or_else(|| corrupt("missing verified capture link"))?;
        if !declarations.is_empty() {
            let position =
                u32::try_from(position).map_err(|_| corrupt("invalid capture position"))?;
            let scope = *self
                .scopes
                .get(&(cursor.site.owner, position))
                .ok_or_else(|| corrupt("missing materialized lexical scope"))?;
            let bindings = self
                .bindings
                .get(&scope)
                .ok_or_else(|| corrupt("missing captured lexical environment"))?;
            if !matches!(self.headers.get(&scope), Some(Object::Ordinary))
                || bindings.len() != declarations.len()
            {
                return Err(corrupt("wrong captured lexical environment shape"));
            }
            // A declaration always has a cell, even before initialization.
            // Free variable reads may legitimately resolve in an outer realm.
            let expected = declarations
                .get(cursor.declaration)
                .ok_or_else(|| corrupt("invalid captured declaration position"))?;
            let binding = bindings
                .get(expected.name.as_str())
                .ok_or_else(|| corrupt("missing captured lexical declaration"))?;
            if binding.mutable != expected.mutable {
                return Err(corrupt(
                    "incorrect mutability of captured lexical declaration",
                ));
            }
            if cursor.declaration + 1 < declarations.len() {
                return Ok(Some(Capture {
                    declaration: cursor.declaration + 1,
                    ..cursor
                }));
            }
        }
        Ok(parent.map(|link| Capture {
            site: cursor.site,
            link,
            declaration: 0,
        }))
    }

    /// Verify the exact loaded Code against one closure site. Class member,
    /// private capture, and synthetic origin relationships still need the
    /// corresponding class-family joins, even after these local flag checks.
    pub(crate) fn verify_site(
        &self,
        site: CodeSite,
        program: &ScriptProgram,
    ) -> Result<SiteObligations, StoreError> {
        self.check_code(site, program)?;
        let group = self
            .callable
            .get(&site.owner)
            .ok_or_else(|| corrupt("missing closure site owner"))?;
        let closure = group
            .closure
            .ok_or_else(|| corrupt("missing closure site record"))?;
        if closure.artifact != site.artifact
            || closure.function != site.function
            || closure.home != site.home
            || closure.global != site.global
        {
            return Err(corrupt("stale closure site obligation"));
        }
        let function = site
            .function
            .checked_sub(1)
            .and_then(|index| program.functions().get(index as usize))
            .ok_or_else(|| corrupt("missing verified Script closure body"))?;
        if matches!(
            function.class_role,
            Some(ClassRole::FieldInitializer | ClassRole::StaticBlock)
        ) {
            return Err(corrupt(
                "private class initializer exposed as a Script closure",
            ));
        }
        if self.derived_constructors.contains(&site.owner)
            && function.class_role != Some(ClassRole::ExplicitDerivedConstructor)
        {
            return Err(corrupt(
                "derived receiver binding names the wrong constructor site",
            ));
        }
        let constructor = matches!(
            function.class_role,
            Some(
                ClassRole::DefaultConstructor
                    | ClassRole::ExplicitConstructor
                    | ClassRole::DefaultDerivedConstructor
                    | ClassRole::ExplicitDerivedConstructor
            )
        );
        let constructible = constructor
            || (!function.is_async
                && !function.is_generator
                && !function.is_arrow
                && function.method.is_none());
        let brand = self.headers.get(&site.owner);
        let valid_brand = if function.method.is_some() {
            matches!(brand, Some(Object::MethodFunction))
        } else if constructible {
            matches!(brand, Some(Object::ConstructibleClosure))
        } else {
            matches!(brand, Some(Object::Function))
        };
        if !valid_brand || (function.inherits_home && !matches!(brand, Some(Object::Function))) {
            return Err(corrupt(
                "Script closure metadata disagrees with verified callable kind",
            ));
        }
        if function.is_generator && !self.prototypes.contains(&site.owner) {
            return Err(corrupt("missing generator function prototype override"));
        }
        let synthetic_home = program.class_arrow_home(site.function).is_some();
        if self.class_constructors.contains(&site.owner) != constructor
            || self.class_members.contains(&site.owner)
                != (function.class_role == Some(ClassRole::Member))
            || self.class_arrows.contains(&site.owner) != synthetic_home
        {
            return Err(corrupt(
                "Script closure class flags disagree with owned companions",
            ));
        }
        if group.arrow_target.is_some() != function.captures_new_target
            || group.derived_arrow.is_some() != function.captures_derived_receiver
            || group.arrow_receiver.is_some()
                != (function.is_arrow && !function.captures_derived_receiver)
            || (group.arrow_target.is_some() && !function.is_arrow)
            || (program.class_arrow_new_target_is_synthetic(site.function)
                && group.arrow_target.flatten().is_some())
        {
            return Err(corrupt(
                "lexical captures disagree with verified Script closure flags",
            ));
        }
        let derived_constructor = if let Some(scope) = group.derived_arrow {
            let (binding, constructor) = self.derived_constructor(scope)?;
            let expected = program
                .derived_arrow_site(site.function)
                .ok_or_else(|| corrupt("missing verified derived arrow site"))?;
            if constructor.artifact != site.artifact
                || constructor.function != expected.constructor
                || constructor.home != site.home
                || constructor.global != site.global
                || self.scopes.get(&(site.owner, constructor.scope_count)) != Some(&scope)
                || group
                    .arrow_target
                    .is_some_and(|target| target != Some(binding.target))
                || !self.class_constructors.contains(&binding.constructor)
            {
                return Err(corrupt(
                    "derived arrow site disagrees with receiver binding authority",
                ));
            }
            Some(binding.constructor)
        } else {
            None
        };
        let explicit_constructor = matches!(
            function.class_role,
            Some(ClassRole::ExplicitConstructor | ClassRole::ExplicitDerivedConstructor)
        );
        if group.method_home.is_some()
            != (function.method.is_some() || function.inherits_home || explicit_constructor)
        {
            return Err(corrupt(
                "method home disagrees with verified Script closure flags",
            ));
        }
        if let Some(home) = group.method_home {
            if !matches!(self.headers.get(&home), Some(Object::Ordinary))
                && !(matches!(self.headers.get(&home), Some(Object::ConstructibleClosure))
                    && self.class_constructors.contains(&home)
                    && (function.inherits_home || function.class_role == Some(ClassRole::Member)))
            {
                return Err(corrupt("method home disagrees with verified home kind"));
            }
        }
        if function.has_self_binding {
            let name: Rc<str> = String::from_utf16(&function.name)
                .map_err(|_| corrupt("invalid verified self-binding name"))?
                .into();
            let binding = closure
                .scope_count
                .checked_sub(1)
                .and_then(|index| self.scopes.get(&(site.owner, index)))
                .filter(|scope| matches!(self.headers.get(scope), Some(Object::Ordinary)))
                .and_then(|scope| self.bindings.get(scope))
                .and_then(|bindings| bindings.get(&name));
            if !matches!(binding, Some(Binding { mutable: false, initialized: true, value: Some(Identity::Object(id)) }) if *id == site.owner)
            {
                return Err(corrupt("missing or invalid immutable closure self binding"));
            }
        }
        Ok(SiteObligations {
            class_role: function.class_role,
            private_captures: program.private_captures(site.function).next().is_some(),
            synthetic_home,
            derived_constructor,
        })
    }
}

#[cfg(test)]
mod tests;
