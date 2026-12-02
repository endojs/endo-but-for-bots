#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v14 as v14;

pub use v14::{Dispatch, Key, ScalarSlot, SymbolId};

pub const PROFILE: &str = "locked-realm-bootstrap-v15";

// req: INTRINSIC-V15-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Predecessor(v14::Id),
    Entries,
    Keys,
    Values,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

const ENTRIES: Id = Id(Identity::Entries);
const KEYS: Id = Id(Identity::Keys);
const VALUES: Id = Id(Identity::Values);

impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Predecessor(id) => id.name(),
            Identity::Entries => "TypedArray.prototype.entries",
            Identity::Keys => "TypedArray.prototype.keys",
            Identity::Values => "TypedArray.prototype.values",
        }
    }

    // req: INTRINSIC-V15-ID-1
    pub fn from_v14(id: v14::Id) -> Self {
        Self(Identity::Predecessor(id))
    }

    // req: INTRINSIC-V15-ID-1
    pub fn as_v14(self) -> Option<v14::Id> {
        match self.0 {
            Identity::Predecessor(id) => Some(id),
            Identity::Entries | Identity::Keys | Identity::Values => None,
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

// req: INTRINSIC-V15-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids = v14::objects()
            .iter()
            .copied()
            .map(Id::from_v14)
            .chain([ENTRIES, KEYS, VALUES])
            .collect::<Vec<_>>();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

fn index(name: &str) -> Option<usize> {
    objects().binary_search_by_key(&name, |id| id.name()).ok()
}

// req: INTRINSIC-V15-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).map(|position| objects()[position])
}

fn lift_value(value: v14::Value) -> Value {
    match value {
        v14::Value::Undefined => Value::Undefined,
        v14::Value::NumberBits(bits) => Value::NumberBits(bits),
        v14::Value::String(string) => Value::String(string),
        v14::Value::Object(id) => Value::Object(Id::from_v14(id)),
        v14::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(own: v14::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v14::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v14::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v14),
            set: set.map(Id::from_v14),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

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

// req: INTRINSIC-V15-SHAPE-1
fn typed_array_own(own: &[v14::OwnProperty]) -> Vec<OwnProperty> {
    let iterator = symbol("iterator").expect("v14 registers the iterator symbol");
    let to_string_tag = symbol("toStringTag").expect("v14 registers the toStringTag symbol");
    let mut properties = Vec::with_capacity(own.len() + 4);
    for &property in own {
        if property.key == Key::String("length") {
            properties.extend([
                locked_data(Key::String("entries"), Value::Object(ENTRIES)),
                locked_data(Key::String("keys"), Value::Object(KEYS)),
            ]);
        }
        if property.key == Key::Symbol(to_string_tag) {
            properties.extend([
                locked_data(Key::String("values"), Value::Object(VALUES)),
                locked_data(Key::Symbol(iterator), Value::Object(VALUES)),
            ]);
        }
        properties.push(lift_property(property));
    }
    properties
}

// req: INTRINSIC-V15-SHAPE-1
fn lift_object(id: v14::Id) -> Object {
    let old = v14::object(id);
    let own = if id.name() == "TypedArray.prototype" {
        typed_array_own(old.own)
    } else {
        old.own.iter().copied().map(lift_property).collect()
    };
    Object {
        prototype: old.prototype.map(Id::from_v14),
        call: old.call,
        construct: old.construct,
        extensible: old.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-V15-SHAPE-1
fn iterator_method(name: &'static str) -> Object {
    let prototype = v14::intrinsic("Function.prototype").expect("v14 has Function.prototype");
    Object {
        prototype: Some(Id::from_v14(prototype)),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: Box::leak(Box::new([
            locked_data(Key::String("length"), Value::NumberBits(0)),
            locked_data(Key::String("name"), Value::String(name)),
        ])),
    }
}

pub fn object(id: Id) -> &'static Object {
    static OBJECTS: OnceLock<Vec<Object>> = OnceLock::new();
    let records = OBJECTS.get_or_init(|| {
        objects()
            .iter()
            .map(|id| match id.0 {
                Identity::Predecessor(old) => lift_object(old),
                Identity::Entries => iterator_method("entries"),
                Identity::Keys => iterator_method("keys"),
                Identity::Values => iterator_method("values"),
            })
            .collect()
    });
    &records[index(id.name()).expect("each Id has an object record")]
}

pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|property| {
        matches!(property.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied()))
    })
}

pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|property| property.key == Key::Symbol(key))
}

pub fn symbols() -> &'static [SymbolId] {
    v14::symbols()
}

pub fn symbol(name: &str) -> Option<SymbolId> {
    v14::symbol(name)
}

pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v14().and_then(v14::scalar_slot)
}

// req: INTRINSIC-V15-SHAPE-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v14::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v14::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v14::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v14::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}

pub fn is_protected(name: &[u16]) -> bool {
    v14::is_protected(name)
}
