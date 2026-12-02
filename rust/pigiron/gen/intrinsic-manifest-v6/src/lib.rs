#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v5 as v5;
pub use v5::{Dispatch, Key, SymbolId};

// req-none: INTRINSIC-V6-HOST-1 — The library uses deterministic in-memory tables with no entropy consumer; verify the linked imports.

pub const PROFILE: &str = "locked-realm-bootstrap-v6";

const GET_OWN_PROPERTY_NAMES_NAME: &str = "Object.getOwnPropertyNames";
const GET_OWN_PROPERTY_SYMBOLS_NAME: &str = "Object.getOwnPropertySymbols";

// req: INTRINSIC-V6-ID-1, INTRINSIC-V6-CLOSED-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v5::Id),
    GetOwnPropertyNames,
    GetOwnPropertySymbols,
}

const GET_OWN_PROPERTY_NAMES: Id = Id(Identity::GetOwnPropertyNames);
const GET_OWN_PROPERTY_SYMBOLS: Id = Id(Identity::GetOwnPropertySymbols);

// req: INTRINSIC-V6-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::GetOwnPropertyNames => GET_OWN_PROPERTY_NAMES_NAME,
            Identity::GetOwnPropertySymbols => GET_OWN_PROPERTY_SYMBOLS_NAME,
        }
    }

    pub fn from_v5(id: v5::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    pub fn as_v5(self) -> Option<v5::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::GetOwnPropertyNames | Identity::GetOwnPropertySymbols => None,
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

// req: INTRINSIC-V6-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Box<[Id]>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v5::objects().iter().copied().map(Id::from_v5).collect();
        ids.extend([GET_OWN_PROPERTY_NAMES, GET_OWN_PROPERTY_SYMBOLS]);
        ids.sort_unstable_by_key(|id| id.name());
        ids.into_boxed_slice()
    })
}

// req: INTRINSIC-V6-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    match name {
        GET_OWN_PROPERTY_NAMES_NAME => Some(GET_OWN_PROPERTY_NAMES),
        GET_OWN_PROPERTY_SYMBOLS_NAME => Some(GET_OWN_PROPERTY_SYMBOLS),
        _ => v5::intrinsic(name).map(Id::from_v5),
    }
}

// req: INTRINSIC-V6-CLOSED-1
fn lift_value(value: v5::Value) -> Value {
    match value {
        v5::Value::Undefined => Value::Undefined,
        v5::Value::NumberBits(bits) => Value::NumberBits(bits),
        v5::Value::String(string) => Value::String(string),
        v5::Value::Object(id) => Value::Object(Id::from_v5(id)),
        v5::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V6-CLOSED-1
fn lift_own(own: &v5::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v5::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v5::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v5),
            set: set.map(Id::from_v5),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

// req: INTRINSIC-V6-SHAPE-1
const fn frozen_data(key: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-CLOSED-1
fn lift_object(id: v5::Id) -> Object {
    let predecessor = v5::object(id);
    let mut own: Vec<_> = predecessor.own.iter().map(lift_own).collect();
    // req: INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-GLOBALS-1
    if id.name() == "Object" {
        let descriptor_index = own
            .iter()
            .position(|row| row.key == Key::String("getOwnPropertyDescriptor"))
            .expect("canonical Object.getOwnPropertyDescriptor");
        own.insert(
            descriptor_index + 1,
            frozen_data("getOwnPropertyNames", Value::Object(GET_OWN_PROPERTY_NAMES)),
        );
        own.insert(
            descriptor_index + 2,
            frozen_data(
                "getOwnPropertySymbols",
                Value::Object(GET_OWN_PROPERTY_SYMBOLS),
            ),
        );
    }
    Object {
        prototype: predecessor.prototype.map(Id::from_v5),
        call: predecessor.call,
        construct: predecessor.construct,
        extensible: predecessor.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-V6-SHAPE-1
fn reflection_method(own: &'static [OwnProperty]) -> Object {
    Object {
        prototype: Some(Id::from_v5(
            v5::intrinsic("Function.prototype").expect("canonical Function.prototype"),
        )),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own,
    }
}

// req: INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-CLOSED-1
pub fn object(id: Id) -> &'static Object {
    const LENGTH: OwnProperty = frozen_data("length", Value::NumberBits(1.0_f64.to_bits()));
    const GET_OWN_PROPERTY_NAMES_OWN: &[OwnProperty] = &[
        LENGTH,
        frozen_data("name", Value::String("getOwnPropertyNames")),
    ];
    const GET_OWN_PROPERTY_SYMBOLS_OWN: &[OwnProperty] = &[
        LENGTH,
        frozen_data("name", Value::String("getOwnPropertySymbols")),
    ];
    static OBJECTS: OnceLock<Box<[Object]>> = OnceLock::new();
    let rows = OBJECTS.get_or_init(|| {
        objects()
            .iter()
            .map(|id| match id.0 {
                Identity::Inherited(id) => lift_object(id),
                Identity::GetOwnPropertyNames => reflection_method(GET_OWN_PROPERTY_NAMES_OWN),
                Identity::GetOwnPropertySymbols => reflection_method(GET_OWN_PROPERTY_SYMBOLS_OWN),
            })
            .collect()
    });
    let index = objects()
        .binary_search_by_key(&id.name(), |candidate| candidate.name())
        .expect("canonical intrinsic identity");
    &rows[index]
}

// req: INTRINSIC-V6-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-V6-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-V6-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    v5::symbols()
}

// req: INTRINSIC-V6-GLOBALS-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    v5::symbol(name)
}

// req: INTRINSIC-V6-GLOBALS-1, INTRINSIC-V6-CLOSED-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Box<[Global]>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v5::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v5::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v5::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v5::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}

// req: INTRINSIC-V6-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v5::is_protected(name)
}
