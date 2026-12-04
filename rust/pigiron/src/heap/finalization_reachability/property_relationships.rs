//! Reciprocal native-68 own-property checks over one logical image.

use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Unbounded},
    sync::Arc,
};

use crate::{
    heap::{
        arguments, array_index, async_from_sync, async_generators, corrupt, decode_admitted_object,
        property_index::OwnKey, string_index, symbol, DynamicSymbolId, Native, Object, ObjectId,
    },
    store::{PointKey, Space, StoreError},
};

use super::{
    authority,
    properties::{self, Descriptor, Role},
    references::LocalNode,
    Identity, PROFILE,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Name {
    String(Arc<[u16]>),
    WellKnown(&'static str),
    Dynamic(DynamicSymbolId),
}

impl From<OwnKey> for Name {
    fn from(key: OwnKey) -> Self {
        match key {
            OwnKey::String(units) => Self::String(units.into()),
            OwnKey::Symbol(id) => Self::WellKnown(id.name()),
            OwnKey::DynamicSymbol(id) => Self::Dynamic(id),
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Shape(ObjectId),
    Property(ObjectId, Name),
    Slot(ObjectId, u64),
    Prototype(ObjectId),
    NonExtensible(ObjectId),
    NonWritableArrayLength(ObjectId),
}

pub(crate) struct Joined {
    owner: ObjectId,
    targets: [Option<Identity>; 3],
}

impl Joined {
    pub(crate) fn edges(self) -> impl Iterator<Item = (LocalNode, LocalNode)> {
        self.targets
            .into_iter()
            .flatten()
            .map(move |target| (LocalNode::Object(self.owner), target.into()))
    }
}

#[derive(Default)]
struct Shape {
    header: Option<(u64, u64)>,
    descriptors: u64,
    slots: u64,
    exact_callee: bool,
}

struct Property {
    symbol: Option<Identity>,
    descriptor: Descriptor,
    enumerable: bool,
}

#[derive(Default)]
struct PropertyRows {
    property: Option<Property>,
    position: Option<u64>,
    enumerable: Option<bool>,
}

struct Slot {
    name: Name,
    ordinal: u64,
}

#[derive(Default)]
pub(crate) struct Image {
    keys: BTreeSet<Key>,
    headers: BTreeMap<ObjectId, Object>,
    symbols: BTreeSet<DynamicSymbolId>,
    shapes: BTreeMap<ObjectId, Shape>,
    properties: BTreeMap<(ObjectId, Name), PropertyRows>,
    slots: BTreeMap<(ObjectId, u64), Slot>,
    ordinals: BTreeSet<(ObjectId, u64)>,
    prototypes: BTreeMap<ObjectId, Option<Identity>>,
}

#[derive(Clone, Copy)]
enum Visit {
    Active { previous: Option<ObjectId> },
    Complete,
}

#[derive(Default)]
pub(crate) struct PrototypeWalk {
    after: Option<ObjectId>,
    next: Option<ObjectId>,
    tail: Option<ObjectId>,
    visited: BTreeMap<ObjectId, Visit>,
}

impl PrototypeWalk {
    pub(crate) fn position(&self) -> [Option<ObjectId>; 3] {
        [self.after, self.next, self.tail]
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T) -> Result<(), StoreError> {
    if slot.is_some() {
        return Err(corrupt("duplicate property companion"));
    }
    *slot = Some(value);
    Ok(())
}

fn increment(count: &mut u64) -> Result<(), StoreError> {
    *count = count
        .checked_add(1)
        .ok_or_else(|| corrupt("property companion count overflow"))?;
    Ok(())
}

impl Image {
    pub(crate) fn observe(&mut self, point: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if point.space == Space::Heap && point.key.first() == Some(&1) {
            if matches!(
                record,
                [async_from_sync::OBJECT_TAG] | [async_generators::HANDLER_TAG]
            ) {
                return Ok(false);
            }
            let owner = ObjectId::read(&point.key[1..])?;
            let object = decode_admitted_object(record, PROFILE)?;
            if let Entry::Vacant(entry) = self.headers.entry(owner) {
                entry.insert(object);
            } else {
                return Err(corrupt("duplicate property owner header"));
            }
            if matches!(object, Object::Arguments) {
                self.shape(owner);
            }
            return Ok(false);
        }
        if point.space == Space::Execution {
            if let Some(suffix) = point.key.strip_prefix(symbol::META) {
                let id = DynamicSymbolId::read(suffix)?;
                symbol::SymbolMeta::decode(record)?;
                if !self.symbols.insert(id) {
                    return Err(corrupt("duplicate property Symbol endpoint header"));
                }
            }
        }
        let Some(role) = properties::decode_point(point, record)? else {
            return Ok(false);
        };
        match role {
            Role::Property {
                owner,
                key,
                symbol_key,
                descriptor,
                enumerable,
                ..
            } => {
                let is_callee = matches!(&key, OwnKey::String(name) if is_name(name, "callee"));
                let rows = self.property_rows(owner, key);
                set_once(
                    &mut rows.property,
                    Property {
                        symbol: symbol_key,
                        descriptor,
                        enumerable,
                    },
                )?;
                let shape = self.shape(owner);
                increment(&mut shape.descriptors)?;
                if is_callee {
                    shape.exact_callee = point == &arguments::callee_key(owner)
                        && record == arguments::callee_record(PROFILE)?;
                }
            }
            Role::Enumerable {
                owner,
                key,
                enumerable,
            } => set_once(&mut self.property_rows(owner, key).enumerable, enumerable)?,
            Role::KeyCount {
                owner,
                count,
                next_ordinal,
            } => set_once(&mut self.shape(owner).header, (count, next_ordinal))?,
            Role::KeySlot {
                owner,
                position,
                ordinal,
                key,
            } => {
                if !self.ordinals.insert((owner, ordinal))
                    || !self.keys.insert(Key::Slot(owner, position))
                {
                    return Err(corrupt("duplicate property slot or ordinal"));
                }
                self.slots.insert(
                    (owner, position),
                    Slot {
                        name: key.into(),
                        ordinal,
                    },
                );
                increment(&mut self.shape(owner).slots)?;
            }
            Role::KeyPosition {
                owner,
                key,
                position,
            } => set_once(&mut self.property_rows(owner, key).position, position)?,
            Role::Prototype { owner, target } => {
                if !self.keys.insert(Key::Prototype(owner)) {
                    return Err(corrupt("duplicate explicit prototype"));
                }
                self.prototypes.insert(owner, target);
            }
            Role::NonExtensible(owner) => {
                if !self.keys.insert(Key::NonExtensible(owner)) {
                    return Err(corrupt("duplicate extensibility marker"));
                }
            }
            Role::NonWritableArrayLength(owner) => {
                if !self.keys.insert(Key::NonWritableArrayLength(owner)) {
                    return Err(corrupt("duplicate array length marker"));
                }
            }
        }
        Ok(true)
    }

    fn shape(&mut self, owner: ObjectId) -> &mut Shape {
        self.keys.insert(Key::Shape(owner));
        self.shapes.entry(owner).or_default()
    }

    fn property_rows(&mut self, owner: ObjectId, name: OwnKey) -> &mut PropertyRows {
        let name = Name::from(name);
        self.shape(owner);
        self.keys.insert(Key::Property(owner, name.clone()));
        self.properties.entry((owner, name)).or_default()
    }

    pub(crate) fn next_key(&self, after: Option<&Key>) -> Option<Key> {
        match after {
            None => self.keys.first(),
            Some(key) => self.keys.range((Excluded(key), Unbounded)).next(),
        }
        .cloned()
    }

    /// Advance a continuation created for this same image after keyed verification.
    /// Each call selects one root, follows one link, or settles one active node.
    pub(crate) fn prototype_step(&self, walk: &mut PrototypeWalk) -> Result<bool, StoreError> {
        if let Some(id) = walk.next {
            match walk.visited.entry(id) {
                Entry::Occupied(entry) => match entry.get() {
                    Visit::Active { .. } => {
                        return Err(corrupt("cyclic stored ordinary prototype chain"))
                    }
                    Visit::Complete => walk.next = None,
                },
                Entry::Vacant(entry) => {
                    let object = self.guest_object(id)?;
                    entry.insert(Visit::Active {
                        previous: walk.tail.replace(id),
                    });
                    walk.next = match (object, self.prototypes.get(&id)) {
                        // An exotic Proxy stops OrdinarySetPrototypeOf before
                        // it can call a trap. A branded revoker is ordinary here.
                        (Object::Proxy(_), _) => None,
                        (_, Some(Some(Identity::Object(parent)))) => Some(*parent),
                        // Null ends the walk. Native defaults, manifest
                        // prototypes, and ByteOut's Function.prototype all
                        // stay in the static manifest and cannot return here.
                        _ => None,
                    };
                }
            }
        } else if let Some(id) = walk.tail {
            let Some(Visit::Active { previous }) = walk.visited.insert(id, Visit::Complete) else {
                return Err(corrupt("inconsistent active prototype path"));
            };
            walk.tail = previous;
        } else {
            let root = match walk.after {
                Some(after) => self.prototypes.range((Excluded(after), Unbounded)).next(),
                None => self.prototypes.first_key_value(),
            };
            let Some((&id, _)) = root else {
                return Ok(true);
            };
            walk.after = Some(id);
            walk.next = Some(id);
        }
        Ok(false)
    }

    pub(crate) fn verify(
        &self,
        key: &Key,
        authority: &authority::Image,
    ) -> Result<Joined, StoreError> {
        if !self.keys.contains(key) {
            return Err(corrupt("unobserved property join coordinate"));
        }
        let owner = match key {
            Key::Shape(owner)
            | Key::Property(owner, _)
            | Key::Slot(owner, _)
            | Key::Prototype(owner)
            | Key::NonExtensible(owner)
            | Key::NonWritableArrayLength(owner) => *owner,
        };
        let object = self.guest_object(owner)?;
        if matches!(object, Object::Proxy(_)) {
            return Err(corrupt("Proxy has ordinary own-property state"));
        }
        let mut targets = [None; 3];
        match key {
            Key::Shape(_) => {
                let shape = &self.shapes[&owner];
                let (count, _) = self.shape_header(owner)?;
                if count != shape.descriptors || count != shape.slots {
                    return Err(corrupt("property count disagrees with indexed extent"));
                }
                if matches!(object, Object::Arguments) && !shape.exact_callee {
                    return Err(corrupt("missing exact restricted arguments callee"));
                }
            }
            Key::Property(_, name) => {
                targets = self.verify_property(owner, object, name, authority)?;
            }
            Key::Slot(_, position) => {
                let (count, next) = self.shape_header(owner)?;
                let slot = &self.slots[&(owner, *position)];
                if *position >= count || slot.ordinal >= next {
                    return Err(corrupt("property slot outside shape extent"));
                }
                let reverse = self.properties.get(&(owner, slot.name.clone()));
                if !reverse
                    .is_some_and(|rows| rows.property.is_some() && rows.position == Some(*position))
                {
                    return Err(corrupt("property slot lacks exact reverse and descriptor"));
                }
            }
            Key::Prototype(_) => {
                if let Some(target) = self.prototypes[&owner] {
                    if matches!(
                        target,
                        Identity::WellKnownSymbol(_) | Identity::DynamicSymbol(_)
                    ) {
                        return Err(corrupt("invalid explicit prototype endpoint"));
                    }
                    self.check_identity(target, false, authority)?;
                    targets[0] = Some(target);
                }
            }
            Key::NonExtensible(_) => (),
            Key::NonWritableArrayLength(_) => {
                if !matches!(object, Object::Array(_)) {
                    return Err(corrupt("array length marker on non-Array"));
                }
            }
        }
        Ok(Joined { owner, targets })
    }

    fn shape_header(&self, owner: ObjectId) -> Result<(u64, u64), StoreError> {
        self.shapes
            .get(&owner)
            .and_then(|shape| shape.header)
            .ok_or_else(|| corrupt("missing property shape aggregate"))
    }

    fn verify_property(
        &self,
        owner: ObjectId,
        object: Object,
        name: &Name,
        authority: &authority::Image,
    ) -> Result<[Option<Identity>; 3], StoreError> {
        let rows = &self.properties[&(owner, name.clone())];
        let property = rows
            .property
            .as_ref()
            .ok_or_else(|| corrupt("property companion without descriptor"))?;
        let position = rows
            .position
            .ok_or_else(|| corrupt("missing property reverse position"))?;
        let (count, next) = self.shape_header(owner)?;
        let slot = self.slots.get(&(owner, position));
        if position >= count || !slot.is_some_and(|slot| &slot.name == name && slot.ordinal < next)
        {
            return Err(corrupt("property descriptor lacks exact slot"));
        }
        let expected_marker = match name {
            Name::String(units) => {
                check_string_key(object, units)?;
                Some(property.enumerable)
            }
            _ => None,
        };
        if rows.enumerable != expected_marker {
            return Err(corrupt(
                "property enumerable marker disagrees with descriptor",
            ));
        }

        let (targets, callable) = match property.descriptor {
            Descriptor::Data { value, .. } => ([property.symbol, value, None], false),
            Descriptor::FunctionMetadata if object.is_callable() => ([None; 3], false),
            Descriptor::FunctionMetadata => {
                return Err(corrupt("function metadata on noncallable owner"));
            }
            Descriptor::Accessor { get, set } => ([property.symbol, get, set], true),
        };
        if let Some(symbol) = targets[0] {
            self.check_identity(symbol, false, authority)?;
        }
        for target in targets[1..].iter().copied().flatten() {
            self.check_identity(target, callable, authority)?;
        }
        Ok(targets)
    }

    fn guest_object(&self, id: ObjectId) -> Result<Object, StoreError> {
        match self.headers.get(&id) {
            Some(object) if !matches!(object, Object::DerivedScope) => Ok(*object),
            _ => Err(corrupt("missing admitted guest object for property")),
        }
    }

    fn check_identity(
        &self,
        identity: Identity,
        callable: bool,
        authority: &authority::Image,
    ) -> Result<(), StoreError> {
        let admitted_callable = match identity {
            Identity::Object(id) => self.guest_object(id)?.is_callable(),
            Identity::ByteOut {
                authority: id,
                operation,
            } => {
                authority.require_endowment(id, operation)?;
                true
            }
            Identity::Intrinsic(id) => Native::from_manifest_id(id).is_callable(PROFILE),
            Identity::DynamicSymbol(id) if !self.symbols.contains(&id) => {
                return Err(corrupt("missing dynamic Symbol property endpoint"));
            }
            Identity::DynamicSymbol(_) | Identity::WellKnownSymbol(_) => false,
        };
        if callable && !admitted_callable {
            return Err(corrupt("property accessor endpoint is not callable"));
        }
        Ok(())
    }
}

fn is_name(units: &[u16], name: &str) -> bool {
    units.iter().copied().eq(name.encode_utf16())
}

fn check_string_key(object: Object, name: &[u16]) -> Result<(), StoreError> {
    let forbidden = match object {
        Object::Array(length) => {
            is_name(name, "length") || array_index(name).is_some_and(|index| index >= length)
        }
        Object::String(length) => is_name(name, "length") || string_index(name, length).is_some(),
        Object::Uint8Array(_) => crate::vm::index_key_for_profile(name, PROFILE).is_some(),
        _ => false,
    };
    if forbidden {
        return Err(corrupt(
            "ordinary descriptor collides with indexed object shape",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
