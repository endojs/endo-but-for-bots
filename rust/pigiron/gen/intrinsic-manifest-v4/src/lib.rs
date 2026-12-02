#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v3 as v3;

// req: INTRINSIC-V4-GLOBALS-1, INTRINSIC-V4-SHAPE-1
pub use v3::{Dispatch, Key, SymbolId};

// req: INTRINSIC-V4-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v4";

// req: INTRINSIC-V4-ID-1, INTRINSIC-V4-CLOSED-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Shared(v3::Id),
    StringIteratorFactory,
    StringIteratorPrototype,
    StringIteratorNext,
}

// req: INTRINSIC-V4-ID-1, INTRINSIC-V4-CLOSED-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Shared(id) => id.name(),
            Identity::StringIteratorFactory => "String.prototype[@@iterator]",
            Identity::StringIteratorPrototype => "StringIteratorPrototype",
            Identity::StringIteratorNext => "StringIteratorPrototype.next",
        }
    }

    pub fn from_v3(id: v3::Id) -> Self {
        Self(Identity::Shared(id))
    }

    pub fn as_v3(self) -> Option<v3::Id> {
        match self.0 {
            Identity::Shared(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

// req: INTRINSIC-V4-CLOSED-1
fn lift_value(value: v3::Value) -> Value {
    match value {
        v3::Value::Undefined => Value::Undefined,
        v3::Value::NumberBits(bits) => Value::NumberBits(bits),
        v3::Value::String(string) => Value::String(string),
        v3::Value::Object(id) => Value::Object(Id::from_v3(id)),
        v3::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-V4-CLOSED-1
fn lift_descriptor(descriptor: &v3::OwnProperty) -> OwnProperty {
    let property = match descriptor.property {
        v3::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v3::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v3),
            set: set.map(Id::from_v3),
        },
    };
    OwnProperty {
        key: descriptor.key,
        enumerable: descriptor.enumerable,
        configurable: descriptor.configurable,
        property,
    }
}

// req: INTRINSIC-V4-GLOBALS-1, INTRINSIC-V4-CLOSED-1
fn lift_global(global: &v3::Global) -> Global {
    let value = match global.value {
        v3::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v3::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v3::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: global.name,
        value,
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

// req: INTRINSIC-V4-SHAPE-1
fn locked_data(key: Key, value: Value) -> OwnProperty {
    OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    }
}

// req: INTRINSIC-V4-SHAPE-1
fn native_function(prototype: Id, name: &'static str) -> Object {
    Object {
        prototype: Some(prototype),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: Box::leak(Box::new([
            locked_data(Key::String("length"), Value::NumberBits(0)),
            locked_data(Key::String("name"), Value::String(name)),
        ])),
    }
}

// req: INTRINSIC-V4-HOST-1
struct Manifest {
    ordered_ids: Vec<Id>,
    objects: Vec<Object>,
}

fn manifest() -> &'static Manifest {
    static MANIFEST: OnceLock<Manifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        let factory = Id(Identity::StringIteratorFactory);
        let iterator = Id(Identity::StringIteratorPrototype);
        let next = Id(Identity::StringIteratorNext);
        let string_prototype = v3::intrinsic("String.prototype").expect("v3 String prototype");
        let function_prototype =
            Id::from_v3(v3::intrinsic("Function.prototype").expect("v3 Function prototype"));
        let iterator_prototype =
            Id::from_v3(v3::intrinsic("Iterator.prototype").expect("v3 Iterator prototype"));

        // req: INTRINSIC-V4-GLOBALS-1, INTRINSIC-V4-SHAPE-1
        let iterator_symbol = v3::symbol("iterator").expect("v3 iterator symbol");
        let to_string_tag = v3::symbol("toStringTag").expect("v3 toStringTag symbol");

        // req: INTRINSIC-V4-CLOSED-1, INTRINSIC-V4-SHAPE-1
        let mut objects: Vec<_> = v3::objects()
            .iter()
            .map(|&id| {
                let old = v3::object(id);
                let mut own: Vec<_> = old.own.iter().map(lift_descriptor).collect();
                if id == string_prototype {
                    own.push(locked_data(
                        Key::Symbol(iterator_symbol),
                        Value::Object(factory),
                    ));
                }
                (
                    Id::from_v3(id),
                    Object {
                        prototype: old.prototype.map(Id::from_v3),
                        call: old.call,
                        construct: old.construct,
                        extensible: old.extensible,
                        own: Box::leak(own.into_boxed_slice()),
                    },
                )
            })
            .collect();

        // req: INTRINSIC-V4-SHAPE-1, INTRINSIC-V4-GLOBALS-1
        objects.push((
            factory,
            native_function(function_prototype, "[Symbol.iterator]"),
        ));
        // req: INTRINSIC-V4-SHAPE-1
        objects.push((
            iterator,
            Object {
                prototype: Some(iterator_prototype),
                call: Dispatch::Absent,
                construct: Dispatch::Absent,
                extensible: false,
                own: Box::leak(Box::new([
                    locked_data(Key::String("next"), Value::Object(next)),
                    locked_data(Key::Symbol(to_string_tag), Value::String("String Iterator")),
                ])),
            },
        ));
        // req: INTRINSIC-V4-SHAPE-1
        objects.push((next, native_function(function_prototype, "next")));

        // req: INTRINSIC-V4-ID-1, INTRINSIC-V4-HOST-1
        objects.sort_unstable_by_key(|(id, _)| id.name());
        let (ordered_ids, objects) = objects.into_iter().unzip();
        Manifest {
            ordered_ids,
            objects,
        }
    })
}

// req: INTRINSIC-V4-ID-1
pub fn objects() -> &'static [Id] {
    &manifest().ordered_ids
}

// req: INTRINSIC-V4-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let ordered = objects();
    ordered
        .binary_search_by(|id| id.name().cmp(name))
        .ok()
        .map(|index| ordered[index])
}

// req: INTRINSIC-V4-CLOSED-1, INTRINSIC-V4-HOST-1
pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    let index = manifest
        .ordered_ids
        .binary_search_by_key(&id.name(), |candidate| candidate.name())
        .expect("canonical v4 intrinsic ID");
    &manifest.objects[index]
}

// req: INTRINSIC-V4-SHAPE-1, INTRINSIC-V4-CLOSED-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| match descriptor.key {
            Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
            Key::Symbol(_) => false,
        })
}

// req: INTRINSIC-V4-SHAPE-1, INTRINSIC-V4-CLOSED-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| descriptor.key == Key::Symbol(key))
}

// req: INTRINSIC-V4-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    v3::symbols()
}

// req: INTRINSIC-V4-GLOBALS-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    v3::symbol(name)
}

// req: INTRINSIC-V4-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| v3::initial_globals().iter().map(lift_global).collect())
}

// req: INTRINSIC-V4-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v3::is_protected(name)
}
