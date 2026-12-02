#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v7 as v7;
use std::sync::OnceLock;

pub use v7::{Dispatch, Key, SymbolId};

// req-none: INTRINSIC-V8-HOST-1 — All supplied data are fixed values or lifted
// from the predecessor's memory-only tables without any host service call.

pub const PROFILE: &str = "locked-realm-bootstrap-v8";

// req: INTRINSIC-V8-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Prior(v7::Id),
    Method(Method),
}

impl Id {
    // req: INTRINSIC-V8-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Prior(id) => id.name(),
            Identity::Method(method) => method.identity(),
        }
    }

    // req: INTRINSIC-V8-ID-1
    pub fn from_v7(id: v7::Id) -> Self {
        Self(Identity::Prior(id))
    }

    // req: INTRINSIC-V8-ID-1
    pub fn as_v7(self) -> Option<v7::Id> {
        match self.0 {
            Identity::Prior(id) => Some(id),
            Identity::Method(_) => None,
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Method {
    IsArray,
    ForEach,
    Pop,
    Push,
}

const METHODS: [Method; 4] = [Method::IsArray, Method::ForEach, Method::Pop, Method::Push];

impl Method {
    // req: INTRINSIC-V8-ID-1
    fn identity(self) -> &'static str {
        match self {
            Self::IsArray => "Array.isArray",
            Self::ForEach => "Array.prototype.forEach",
            Self::Pop => "Array.prototype.pop",
            Self::Push => "Array.prototype.push",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::IsArray => "isArray",
            Self::ForEach => "forEach",
            Self::Pop => "pop",
            Self::Push => "push",
        }
    }

    fn length_bits(self) -> u64 {
        match self {
            Self::Pop => 0x0000_0000_0000_0000,
            _ => 0x3ff0_0000_0000_0000,
        }
    }

    fn descriptor(self) -> OwnProperty {
        frozen(
            Key::String(self.key()),
            Value::Object(Id(Identity::Method(self))),
        )
    }
}

const fn frozen(key: Key, value: Value) -> OwnProperty {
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

// req: INTRINSIC-V8-ID-1
pub fn objects() -> &'static [Id] {
    static OBJECTS: OnceLock<Vec<Id>> = OnceLock::new();
    OBJECTS.get_or_init(|| {
        let mut ids: Vec<_> = v7::objects()
            .iter()
            .copied()
            .map(Id::from_v7)
            .chain(METHODS.map(|method| Id(Identity::Method(method))))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

// req: INTRINSIC-V8-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    METHODS
        .into_iter()
        .find(|method| method.identity() == name)
        .map(|method| Id(Identity::Method(method)))
        .or_else(|| v7::intrinsic(name).map(Id::from_v7))
}

// req: INTRINSIC-V8-SHAPE-1, INTRINSIC-V8-GRAPH-1
fn method_object(method: Method) -> &'static Object {
    static SLOT: [OnceLock<MethodShape>; 4] = [const { OnceLock::new() }; 4];

    struct MethodShape {
        own: [OwnProperty; 2],
        object: OnceLock<Object>,
    }

    let cached = SLOT[method as usize].get_or_init(|| MethodShape {
        own: [
            frozen(
                Key::String("length"),
                Value::NumberBits(method.length_bits()),
            ),
            frozen(Key::String("name"), Value::String(method.key())),
        ],
        object: OnceLock::new(),
    });
    cached.object.get_or_init(|| Object {
        prototype: Some(Id::from_v7(
            v7::intrinsic("Function.prototype").expect("predecessor Function.prototype"),
        )),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: &cached.own,
    })
}

// req: INTRINSIC-V8-GRAPH-1
fn lift_value(value: v7::Value) -> Value {
    match value {
        v7::Value::Undefined => Value::Undefined,
        v7::Value::NumberBits(bits) => Value::NumberBits(bits),
        v7::Value::String(value) => Value::String(value),
        v7::Value::Object(id) => Value::Object(Id::from_v7(id)),
        v7::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V8-GRAPH-1
fn lift_property(own: &v7::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property: match own.property {
            v7::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v7::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v7),
                set: set.map(Id::from_v7),
            },
        },
    }
}

// req: INTRINSIC-V8-SHAPE-1
fn insert_array_methods(id: v7::Id, predecessor: &[v7::OwnProperty]) -> Vec<OwnProperty> {
    let mut own = Vec::with_capacity(predecessor.len());
    for property in predecessor {
        if id.name() == "Array.prototype" {
            match property.key {
                Key::String("join") => own.push(Method::ForEach.descriptor()),
                Key::String("values") => {
                    own.extend([Method::Pop.descriptor(), Method::Push.descriptor()]);
                }
                _ => {}
            }
        }
        own.push(lift_property(property));
    }
    if id.name() == "Array" {
        own.push(Method::IsArray.descriptor());
    }
    own
}

// req: INTRINSIC-V8-GRAPH-1
fn prior_object(id: v7::Id) -> &'static Object {
    #[derive(Default)]
    struct Shape {
        own: OnceLock<Vec<OwnProperty>>,
        object: OnceLock<Object>,
    }

    static SHAPES: OnceLock<Vec<Shape>> = OnceLock::new();
    let prior_ids = v7::objects();
    let index = prior_ids
        .binary_search_by_key(&id.name(), |candidate| candidate.name())
        .expect("predecessor enumerates its identity");
    let shapes = SHAPES.get_or_init(|| (0..prior_ids.len()).map(|_| Shape::default()).collect());
    let cached = &shapes[index];
    cached.object.get_or_init(|| {
        let predecessor = v7::object(id);
        Object {
            prototype: predecessor.prototype.map(Id::from_v7),
            call: predecessor.call,
            construct: predecessor.construct,
            extensible: predecessor.extensible,
            own: cached
                .own
                .get_or_init(|| insert_array_methods(id, predecessor.own)),
        }
    })
}

// req: INTRINSIC-V8-GRAPH-1
pub fn object(id: Id) -> &'static Object {
    match id.0 {
        Identity::Prior(id) => prior_object(id),
        Identity::Method(method) => method_object(method),
    }
}

// req: INTRINSIC-V8-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|property| match property.key {
        Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-V8-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|property| property.key == Key::Symbol(key))
}

// req: INTRINSIC-V8-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    v7::symbols()
}

// req: INTRINSIC-V8-GLOBALS-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    v7::symbol(name)
}

// req: INTRINSIC-V8-GLOBALS-1, INTRINSIC-V8-GRAPH-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v7::initial_globals()
            .iter()
            .map(|row| Global {
                name: row.name,
                value: match row.value {
                    v7::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v7::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v7::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: row.writable,
                enumerable: row.enumerable,
                configurable: row.configurable,
            })
            .collect()
    })
}

// req: INTRINSIC-V8-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v7::is_protected(name)
}
