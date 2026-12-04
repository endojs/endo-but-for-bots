#![forbid(unsafe_code)]

use std::sync::LazyLock;

use pigiron_intrinsic_manifest_v28 as v28;

// req: INTRINSIC-PROXY-LIFT-1
pub use v28::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v29";

// req: INTRINSIC-PROXY-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v28::Id),
    Added(&'static str),
}

// req: INTRINSIC-PROXY-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Added(name) => name,
        }
    }

    pub fn from_v28(id: v28::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    pub fn as_v28(self) -> Option<v28::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::Added(_) => None,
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

struct Method {
    name: &'static str,
    length: f64,
}

impl Method {
    fn key(&self) -> &'static str {
        self.name.split_once('.').expect("qualified method name").1
    }

    fn id(&self) -> Id {
        Id(Identity::Added(self.name))
    }

    fn descriptor(&self) -> OwnProperty {
        locked_data(self.key(), Value::Object(self.id()))
    }
}

// req: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-OBJECT-1
const OBJECT_METHODS: [Method; 3] = [
    Method {
        name: "Object.assign",
        length: 2.0,
    },
    Method {
        name: "Object.isSealed",
        length: 1.0,
    },
    Method {
        name: "Object.seal",
        length: 1.0,
    },
];

// req: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-REFLECT-1
const REFLECT_METHODS: [Method; 10] = [
    Method {
        name: "Reflect.defineProperty",
        length: 3.0,
    },
    Method {
        name: "Reflect.deleteProperty",
        length: 2.0,
    },
    Method {
        name: "Reflect.get",
        length: 2.0,
    },
    Method {
        name: "Reflect.getOwnPropertyDescriptor",
        length: 2.0,
    },
    Method {
        name: "Reflect.getPrototypeOf",
        length: 1.0,
    },
    Method {
        name: "Reflect.has",
        length: 2.0,
    },
    Method {
        name: "Reflect.isExtensible",
        length: 1.0,
    },
    Method {
        name: "Reflect.preventExtensions",
        length: 1.0,
    },
    Method {
        name: "Reflect.set",
        length: 3.0,
    },
    Method {
        name: "Reflect.setPrototypeOf",
        length: 2.0,
    },
];

// req: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-SHAPE-1
const PROXY: Id = Id(Identity::Added("Proxy"));
const REVOCABLE: Method = Method {
    name: "Proxy.revocable",
    length: 2.0,
};

// req: INTRINSIC-PROXY-LIFT-1
fn lift_value(value: v28::Value) -> Value {
    match value {
        v28::Value::Undefined => Value::Undefined,
        v28::Value::NumberBits(bits) => Value::NumberBits(bits),
        v28::Value::String(string) => Value::String(string),
        v28::Value::Object(id) => Value::Object(Id::from_v28(id)),
        v28::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-PROXY-LIFT-1
fn lift_descriptor(row: &v28::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v28::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v28::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v28),
            set: set.map(Id::from_v28),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

// req: INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-REFLECT-1
fn locked_data(key: &'static str, value: Value) -> OwnProperty {
    OwnProperty {
        key: Key::String(key),
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    }
}

// req: INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-REFLECT-1
fn extend_methods(
    mut own: Vec<OwnProperty>,
    metadata_count: usize,
    methods: &[Method],
) -> Vec<OwnProperty> {
    for method in methods {
        let offset = own[metadata_count..].partition_point(|row| match row.key {
            Key::String(name) => name < method.key(),
            Key::Symbol(_) => false,
        });
        own.insert(metadata_count + offset, method.descriptor());
    }
    own
}

// req: INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-REFLECT-1
fn lift_object(id: v28::Id) -> Object {
    let prior = v28::object(id);
    let own = prior.own.iter().map(lift_descriptor).collect();
    let own = match id.name() {
        "Object" => extend_methods(own, 3, &OBJECT_METHODS),
        "Reflect" => extend_methods(own, 0, &REFLECT_METHODS),
        _ => own,
    };
    Object {
        prototype: prior.prototype.map(Id::from_v28),
        call: prior.call,
        construct: prior.construct,
        extensible: prior.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-SHAPE-1
fn function_metadata(name: &'static str, length: f64) -> [OwnProperty; 2] {
    [
        locked_data("length", Value::NumberBits(length.to_bits())),
        locked_data("name", Value::String(name)),
    ]
}

// req: INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-REFLECT-1
fn method_object(method: &Method, prototype: Id) -> Object {
    Object {
        prototype: Some(prototype),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: Box::leak(Box::new(function_metadata(method.key(), method.length))),
    }
}

// req: INTRINSIC-PROXY-SHAPE-1
fn proxy_object(prototype: Id) -> Object {
    let [length, name] = function_metadata(PROXY.name(), 2.0);
    Object {
        prototype: Some(prototype),
        call: Dispatch::ThrowTypeError,
        construct: Dispatch::Native,
        extensible: false,
        own: Box::leak(Box::new([length, name, REVOCABLE.descriptor()])),
    }
}

// req: INTRINSIC-PROXY-GLOBALS-1
fn lift_globals() -> Box<[Global]> {
    let mut globals = Vec::with_capacity(v28::initial_globals().len() + 1);
    for prior in v28::initial_globals() {
        let value = match prior.value {
            v28::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v28::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v28::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        globals.push(Global {
            name: prior.name,
            value,
            writable: prior.writable,
            enumerable: prior.enumerable,
            configurable: prior.configurable,
        });
        if prior.name == "Promise" {
            globals.push(Global {
                name: PROXY.name(),
                value: GlobalValue::Static(Value::Object(PROXY)),
                writable: false,
                enumerable: false,
                configurable: false,
            });
        }
    }
    globals.into_boxed_slice()
}

struct Manifest {
    ids: Box<[Id]>,
    descriptors: Box<[Object]>,
    globals: Box<[Global]>,
}

// req: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-QUERY-1
static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    let function_prototype =
        Id::from_v28(v28::intrinsic("Function.prototype").expect("inherited Function.prototype"));
    let mut entries: Vec<_> = v28::objects()
        .iter()
        .map(|&id| (Id::from_v28(id), lift_object(id)))
        .collect();
    entries.push((PROXY, proxy_object(function_prototype)));
    for method in OBJECT_METHODS
        .iter()
        .chain(&REFLECT_METHODS)
        .chain([&REVOCABLE])
    {
        entries.push((method.id(), method_object(method, function_prototype)));
    }
    entries.sort_unstable_by_key(|(id, _)| id.name());
    let (ids, descriptors): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
    Manifest {
        ids: ids.into_boxed_slice(),
        descriptors: descriptors.into_boxed_slice(),
        globals: lift_globals(),
    }
});

// req: INTRINSIC-PROXY-ID-1
pub fn objects() -> &'static [Id] {
    &MANIFEST.ids
}

// req: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-QUERY-1
pub fn intrinsic(name: &str) -> Option<Id> {
    objects()
        .binary_search_by(|id| id.name().cmp(name))
        .ok()
        .map(|index| objects()[index])
}

// req: INTRINSIC-PROXY-QUERY-1
pub fn object(id: Id) -> &'static Object {
    let index = objects()
        .binary_search_by_key(&id.name(), |entry| entry.name())
        .expect("intrinsic ID belongs to the manifest");
    &MANIFEST.descriptors[index]
}

// req: INTRINSIC-PROXY-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|row| match row.key {
        Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-PROXY-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v28().and_then(v28::scalar_slot)
}

// req: INTRINSIC-PROXY-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    &MANIFEST.globals
}

// req: INTRINSIC-PROXY-GLOBALS-1, INTRINSIC-PROXY-QUERY-1
pub fn is_protected(name: &[u16]) -> bool {
    PROXY.name().encode_utf16().eq(name.iter().copied()) || v28::is_protected(name)
}
