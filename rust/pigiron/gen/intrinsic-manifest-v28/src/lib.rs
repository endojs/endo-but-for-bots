#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v27 as v27;

// req: INTRINSIC-JSON-GLOBALS-1, INTRINSIC-JSON-QUERY-1
pub use v27::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-JSON-ROUTE-1
pub const PROFILE: &str = "locked-realm-bootstrap-v28";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

// req: INTRINSIC-JSON-ID-1, INTRINSIC-JSON-LIFT-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v27::Id),
    Json,
    Parse,
    Stringify,
}

const JSON: Id = Id(Identity::Json);
const PARSE: Id = Id(Identity::Parse);
const STRINGIFY: Id = Id(Identity::Stringify);

impl Id {
    // req: INTRINSIC-JSON-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Json => "JSON",
            Identity::Parse => "JSON.parse",
            Identity::Stringify => "JSON.stringify",
        }
    }

    // req: INTRINSIC-JSON-LIFT-1
    pub fn from_v27(id: v27::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    // req: INTRINSIC-JSON-ID-1, INTRINSIC-JSON-LIFT-1
    pub fn as_v27(self) -> Option<v27::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::Json | Identity::Parse | Identity::Stringify => None,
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

// req: INTRINSIC-JSON-ID-1, INTRINSIC-JSON-LIFT-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Box<[Id]>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids = Vec::with_capacity(v27::objects().len() + 3);
        ids.extend(v27::objects().iter().copied().map(Id::from_v27));
        ids.extend([JSON, PARSE, STRINGIFY]);
        ids.sort_unstable_by_key(|id| id.name());
        ids.into_boxed_slice()
    })
}

// req: INTRINSIC-JSON-QUERY-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let ids = objects();
    ids.binary_search_by(|id| id.name().cmp(name))
        .ok()
        .map(|index| ids[index])
}

// req: INTRINSIC-JSON-LIFT-1
fn lift_value(value: v27::Value) -> Value {
    match value {
        v27::Value::Undefined => Value::Undefined,
        v27::Value::NumberBits(bits) => Value::NumberBits(bits),
        v27::Value::String(text) => Value::String(text),
        v27::Value::Object(id) => Value::Object(Id::from_v27(id)),
        v27::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-JSON-LIFT-1
fn lift_row(row: &v27::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property: match row.property {
            v27::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v27::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v27),
                set: set.map(Id::from_v27),
            },
        },
    }
}

// req: INTRINSIC-JSON-SHAPE-1
const fn frozen_data(key: Key, value: Value) -> OwnProperty {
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

// req: INTRINSIC-JSON-SHAPE-1
fn namespace_rows() -> &'static [OwnProperty] {
    static ROWS: OnceLock<[OwnProperty; 3]> = OnceLock::new();
    ROWS.get_or_init(|| {
        let tag = symbol("toStringTag").expect("v27 includes the well-known toStringTag Symbol");
        [
            frozen_data(Key::String("parse"), Value::Object(PARSE)),
            frozen_data(Key::String("stringify"), Value::Object(STRINGIFY)),
            frozen_data(Key::Symbol(tag), Value::String("JSON")),
        ]
    })
}

// req: INTRINSIC-JSON-SHAPE-1
static PARSE_ROWS: [OwnProperty; 2] = [
    frozen_data(
        Key::String("length"),
        Value::NumberBits(0x4000_0000_0000_0000),
    ),
    frozen_data(Key::String("name"), Value::String("parse")),
];

// req: INTRINSIC-JSON-SHAPE-1
static STRINGIFY_ROWS: [OwnProperty; 2] = [
    frozen_data(
        Key::String("length"),
        Value::NumberBits(0x4008_0000_0000_0000),
    ),
    frozen_data(Key::String("name"), Value::String("stringify")),
];

// req: INTRINSIC-JSON-SHAPE-1, INTRINSIC-JSON-ROUTE-1
fn json_object(id: Id) -> Object {
    let (prototype, call, own) = match id.0 {
        Identity::Json => ("Object.prototype", Dispatch::Absent, namespace_rows()),
        Identity::Parse => (
            "Function.prototype",
            Dispatch::Native,
            PARSE_ROWS.as_slice(),
        ),
        Identity::Stringify => (
            "Function.prototype",
            Dispatch::Native,
            STRINGIFY_ROWS.as_slice(),
        ),
        Identity::Inherited(_) => unreachable!("only JSON identities have local records"),
    };
    Object {
        prototype: Some(Id::from_v27(
            v27::intrinsic(prototype).expect("v27 includes the JSON prototypes"),
        )),
        call,
        construct: Dispatch::Absent,
        extensible: false,
        own,
    }
}

// req: INTRINSIC-JSON-LIFT-1, INTRINSIC-JSON-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    static ROWS: OnceLock<Box<[Box<[OwnProperty]>]>> = OnceLock::new();
    static OBJECTS: OnceLock<Box<[Object]>> = OnceLock::new();

    let records = OBJECTS.get_or_init(|| {
        let prior = v27::objects();
        let rows = ROWS.get_or_init(|| {
            prior
                .iter()
                .map(|&id| v27::object(id).own.iter().map(lift_row).collect())
                .collect()
        });
        let mut records = Vec::with_capacity(prior.len() + 3);
        records.extend(prior.iter().zip(rows.iter()).map(|(&id, own)| {
            let inherited = v27::object(id);
            Object {
                prototype: inherited.prototype.map(Id::from_v27),
                call: inherited.call,
                construct: inherited.construct,
                extensible: inherited.extensible,
                own,
            }
        }));
        records.extend([
            json_object(JSON),
            json_object(PARSE),
            json_object(STRINGIFY),
        ]);
        records.into_boxed_slice()
    });

    let prior = v27::objects();
    let index = match id.0 {
        Identity::Inherited(id) => prior
            .binary_search_by_key(&id.name(), |prior| prior.name())
            .expect("v27 enumerates every v27 identity"),
        Identity::Json => prior.len(),
        Identity::Parse => prior.len() + 1,
        Identity::Stringify => prior.len() + 2,
    };
    &records[index]
}

// req: INTRINSIC-JSON-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-JSON-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-JSON-LIFT-1, INTRINSIC-JSON-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v27().and_then(v27::scalar_slot)
}

fn lift_global(global: &v27::Global) -> Global {
    Global {
        name: global.name,
        value: match global.value {
            v27::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v27::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v27::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

// req: INTRINSIC-JSON-GLOBALS-1, INTRINSIC-JSON-ROUTE-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Box<[Global]>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        let prior = v27::initial_globals();
        let mut globals = Vec::with_capacity(prior.len() + 1);
        for global in prior {
            globals.push(lift_global(global));
            if global.name == "Iterator" {
                globals.push(Global {
                    name: JSON.name(),
                    value: GlobalValue::Static(Value::Object(JSON)),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                });
            }
        }
        globals.into_boxed_slice()
    })
}

// req: INTRINSIC-JSON-GLOBALS-1, INTRINSIC-JSON-QUERY-1
pub fn is_protected(name: &[u16]) -> bool {
    JSON.name().encode_utf16().eq(name.iter().copied()) || v27::is_protected(name)
}
