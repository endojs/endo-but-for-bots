#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v31 as v31;

// req: INTRINSIC-NUMGLOBAL-GRAPH-1
pub use v31::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v32";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

// req: INTRINSIC-NUMGLOBAL-IDS-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v31::Id),
    Numeric(NumericGlobal),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum NumericGlobal {
    IsFinite,
    IsNaN,
    ParseFloat,
    ParseInt,
}

// req: INTRINSIC-NUMGLOBAL-IDS-1, INTRINSIC-NUMGLOBAL-GLOBALS-1
const NUMERIC_GLOBALS: [NumericGlobal; 4] = [
    NumericGlobal::IsFinite,
    NumericGlobal::IsNaN,
    NumericGlobal::ParseFloat,
    NumericGlobal::ParseInt,
];

impl NumericGlobal {
    // req: INTRINSIC-NUMGLOBAL-IDS-1
    fn name(self) -> &'static str {
        match self {
            Self::IsFinite => "isFinite",
            Self::IsNaN => "isNaN",
            Self::ParseFloat => "parseFloat",
            Self::ParseInt => "parseInt",
        }
    }

    fn id(self) -> Id {
        Id(Identity::Numeric(self))
    }

    // req: INTRINSIC-NUMGLOBAL-FUNCTIONS-1
    fn length(self) -> Value {
        let bits = match self {
            Self::ParseInt => 0x4000_0000_0000_0000,
            _ => 0x3ff0_0000_0000_0000,
        };
        Value::NumberBits(bits)
    }
}

// req: INTRINSIC-NUMGLOBAL-IDS-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Numeric(global) => global.name(),
        }
    }

    pub fn from_v31(id: v31::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    pub fn as_v31(self) -> Option<v31::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::Numeric(_) => None,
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

// req: INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-GLOBALS-1
fn lift_value(value: v31::Value) -> Value {
    match value {
        v31::Value::Undefined => Value::Undefined,
        v31::Value::NumberBits(bits) => Value::NumberBits(bits),
        v31::Value::String(string) => Value::String(string),
        v31::Value::Object(id) => Value::Object(Id::from_v31(id)),
        v31::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-NUMGLOBAL-GRAPH-1
fn lift_own(row: &v31::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v31::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v31::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v31),
            set: set.map(Id::from_v31),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

// req: INTRINSIC-NUMGLOBAL-EDGES-1, INTRINSIC-NUMGLOBAL-FUNCTIONS-1
fn frozen_data(key: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-NUMGLOBAL-GRAPH-1
fn lift_object(id: v31::Id) -> Object {
    let inherited = v31::object(id);
    let mut own: Vec<_> = inherited.own.iter().map(lift_own).collect();
    // req: INTRINSIC-NUMGLOBAL-EDGES-1
    if id.name() == "Number" {
        let index = own
            .iter()
            .position(|row| row.key == Key::String("POSITIVE_INFINITY"))
            .expect("v31 Number has a POSITIVE_INFINITY property");
        own.splice(
            index..index,
            [NumericGlobal::ParseFloat, NumericGlobal::ParseInt]
                .map(|parser| frozen_data(parser.name(), Value::Object(parser.id()))),
        );
    }
    Object {
        prototype: inherited.prototype.map(Id::from_v31),
        call: inherited.call,
        construct: inherited.construct,
        extensible: inherited.extensible,
        own: own.leak(),
    }
}

// req: INTRINSIC-NUMGLOBAL-FUNCTIONS-1
fn numeric_object(global: NumericGlobal) -> Object {
    let prototype = v31::intrinsic("Function.prototype").expect("v31 contains Function.prototype");
    Object {
        prototype: Some(Id::from_v31(prototype)),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: Box::leak(Box::new([
            frozen_data("length", global.length()),
            frozen_data("name", Value::String(global.name())),
        ])),
    }
}

// req: INTRINSIC-NUMGLOBAL-IDS-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v31::objects()
            .iter()
            .copied()
            .map(Id::from_v31)
            .chain(NUMERIC_GLOBALS.map(NumericGlobal::id))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

fn index(name: &str) -> Result<usize, usize> {
    objects().binary_search_by(|id| id.name().as_bytes().cmp(name.as_bytes()))
}

// req: INTRINSIC-NUMGLOBAL-IDS-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).ok().map(|position| objects()[position])
}

// req: INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-FUNCTIONS-1
pub fn object(id: Id) -> &'static Object {
    static RECORDS: OnceLock<Vec<Object>> = OnceLock::new();
    let records = RECORDS.get_or_init(|| {
        objects()
            .iter()
            .map(|id| match id.0 {
                Identity::Inherited(id) => lift_object(id),
                Identity::Numeric(global) => numeric_object(global),
            })
            .collect()
    });
    &records[index(id.name()).expect("every v32 ID is enumerated")]
}

// req: INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-EDGES-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|row| match row.key {
        Key::String(string) => matches_utf16(string, key),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-NUMGLOBAL-GRAPH-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-FUNCTIONS-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v31().and_then(v31::scalar_slot)
}

// req: INTRINSIC-NUMGLOBAL-GLOBALS-1
fn lift_global(global: &v31::Global) -> Global {
    let value = match global.value {
        v31::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v31::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v31::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: global.name,
        value,
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

// req: INTRINSIC-NUMGLOBAL-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v31::initial_globals()
            .iter()
            .map(lift_global)
            .chain(NUMERIC_GLOBALS.map(|global| Global {
                name: global.name(),
                value: GlobalValue::Static(Value::Object(global.id())),
                writable: false,
                enumerable: false,
                configurable: false,
            }))
            .collect()
    })
}

fn matches_utf16(name: &str, key: &[u16]) -> bool {
    name.encode_utf16().eq(key.iter().copied())
}

// req: INTRINSIC-NUMGLOBAL-PROTECT-1
pub fn is_protected(name: &[u16]) -> bool {
    v31::is_protected(name)
        || NUMERIC_GLOBALS
            .iter()
            .any(|global| matches_utf16(global.name(), name))
}
