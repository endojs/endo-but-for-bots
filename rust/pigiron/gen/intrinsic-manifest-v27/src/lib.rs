#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v26 as v26;

// req: INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1, INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1
pub use v26::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v27";

// req: INTRINSIC-OBJECT-DESCRIPTORS-ID-1, INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v26::Id),
    DefineProperties,
    GetOwnPropertyDescriptors,
}

const DEFINE_PROPERTIES: Id = Id(Identity::DefineProperties);
const GET_OWN_PROPERTY_DESCRIPTORS: Id = Id(Identity::GetOwnPropertyDescriptors);

impl Id {
    // req: INTRINSIC-OBJECT-DESCRIPTORS-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::DefineProperties => "Object.defineProperties",
            Identity::GetOwnPropertyDescriptors => "Object.getOwnPropertyDescriptors",
        }
    }

    // req: INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
    pub fn from_v26(id: v26::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    // req: INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
    pub fn as_v26(self) -> Option<v26::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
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

// req: INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
fn lift_value(value: v26::Value) -> Value {
    match value {
        v26::Value::Undefined => Value::Undefined,
        v26::Value::NumberBits(bits) => Value::NumberBits(bits),
        v26::Value::String(text) => Value::String(text),
        v26::Value::Object(id) => Value::Object(Id::from_v26(id)),
        v26::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
fn lift_property(row: &v26::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v26::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v26::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v26),
            set: set.map(Id::from_v26),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-SHAPE-1
const fn frozen(key: &'static str, value: Value) -> OwnProperty {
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

const DEFINE_ROWS: &[OwnProperty] = &[
    frozen("length", Value::NumberBits(0x4000_0000_0000_0000)),
    frozen("name", Value::String("defineProperties")),
];
const DESCRIPTOR_ROWS: &[OwnProperty] = &[
    frozen("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
    frozen("name", Value::String("getOwnPropertyDescriptors")),
];

// req: INTRINSIC-OBJECT-DESCRIPTORS-SHAPE-1, INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
fn inherited_rows(id: v26::Id) -> Box<[OwnProperty]> {
    let inherited = v26::object(id).own;
    if id.name() != "Object" {
        return inherited.iter().map(lift_property).collect();
    }

    let mut rows = Vec::with_capacity(inherited.len() + 2);
    for row in inherited {
        if row.key == Key::String("defineProperty") {
            rows.push(frozen("defineProperties", Value::Object(DEFINE_PROPERTIES)));
        }
        rows.push(lift_property(row));
        if row.key == Key::String("getOwnPropertyDescriptor") {
            rows.push(frozen(
                "getOwnPropertyDescriptors",
                Value::Object(GET_OWN_PROPERTY_DESCRIPTORS),
            ));
        }
    }
    rows.into_boxed_slice()
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Box<[Id]>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v26::objects().iter().copied().map(Id::from_v26).collect();
        ids.extend([DEFINE_PROPERTIES, GET_OWN_PROPERTY_DESCRIPTORS]);
        ids.sort_unstable_by_key(|id| id.name());
        ids.into_boxed_slice()
    })
}

fn index(name: &str) -> Option<usize> {
    objects().binary_search_by(|id| id.name().cmp(name)).ok()
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).map(|position| objects()[position])
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-SHAPE-1, INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
pub fn object(id: Id) -> &'static Object {
    static ROWS: OnceLock<Box<[Box<[OwnProperty]>]>> = OnceLock::new();
    static RECORDS: OnceLock<Box<[Object]>> = OnceLock::new();
    let records = RECORDS.get_or_init(|| {
        let ids = objects();
        let rows = ROWS.get_or_init(|| {
            ids.iter()
                .map(|id| match id.0 {
                    Identity::Inherited(prior) => inherited_rows(prior),
                    Identity::DefineProperties => DEFINE_ROWS.into(),
                    Identity::GetOwnPropertyDescriptors => DESCRIPTOR_ROWS.into(),
                })
                .collect()
        });
        let function_prototype = intrinsic("Function.prototype");
        ids.iter()
            .zip(rows.iter())
            .map(|(id, own)| match id.as_v26() {
                Some(prior) => {
                    let inherited = v26::object(prior);
                    Object {
                        prototype: inherited.prototype.map(Id::from_v26),
                        call: inherited.call,
                        construct: inherited.construct,
                        extensible: inherited.extensible,
                        own,
                    }
                }
                None => Object {
                    prototype: function_prototype,
                    call: Dispatch::Native,
                    construct: Dispatch::Absent,
                    extensible: false,
                    own,
                },
            })
            .collect()
    });
    &records[index(id.name()).expect("manifest contains every revision-local identity")]
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1, INTRINSIC-OBJECT-DESCRIPTORS-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v26().and_then(v26::scalar_slot)
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Box<[Global]>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v26::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v26::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v26::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v26::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}

// req: INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v26::is_protected(name)
}
