#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v9 as v9;

pub use v9::{Dispatch, Key, SymbolId};

pub const PROFILE: &str = "locked-realm-bootstrap-v10";

// req: INTRINSIC-V10-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Predecessor(v9::Id),
    Scalar(Scalar),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Scalar {
    Boolean,
    BooleanPrototype,
    BooleanToString,
    BooleanValueOf,
    Number,
    NumberIsFinite,
    NumberIsInteger,
    NumberIsNaN,
    NumberIsSafeInteger,
    NumberPrototype,
    NumberToString,
    NumberValueOf,
}

impl Scalar {
    fn name(self) -> &'static str {
        match self {
            Self::Boolean => "Boolean",
            Self::BooleanPrototype => "Boolean.prototype",
            Self::BooleanToString => "Boolean.prototype.toString",
            Self::BooleanValueOf => "Boolean.prototype.valueOf",
            Self::Number => "Number",
            Self::NumberIsFinite => "Number.isFinite",
            Self::NumberIsInteger => "Number.isInteger",
            Self::NumberIsNaN => "Number.isNaN",
            Self::NumberIsSafeInteger => "Number.isSafeInteger",
            Self::NumberPrototype => "Number.prototype",
            Self::NumberToString => "Number.prototype.toString",
            Self::NumberValueOf => "Number.prototype.valueOf",
        }
    }

    const fn id(self) -> Id {
        Id(Identity::Scalar(self))
    }
}

use Scalar::*;

impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Predecessor(id) => id.name(),
            Identity::Scalar(scalar) => scalar.name(),
        }
    }

    pub fn from_v9(id: v9::Id) -> Self {
        Self(Identity::Predecessor(id))
    }

    pub fn as_v9(self) -> Option<v9::Id> {
        match self.0 {
            Identity::Predecessor(id) => Some(id),
            Identity::Scalar(_) => None,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarSlot {
    BooleanData(bool),
    NumberData(u64),
}

// req: INTRINSIC-V10-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v9::objects().iter().copied().map(Id::from_v9).collect();
        ids.extend(
            [
                Boolean,
                BooleanPrototype,
                BooleanToString,
                BooleanValueOf,
                Number,
                NumberIsFinite,
                NumberIsInteger,
                NumberIsNaN,
                NumberIsSafeInteger,
                NumberPrototype,
                NumberToString,
                NumberValueOf,
            ]
            .map(Scalar::id),
        );
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

pub fn intrinsic(name: &str) -> Option<Id> {
    object_index(name).ok().map(|index| objects()[index])
}

fn object_index(name: &str) -> Result<usize, usize> {
    objects().binary_search_by(|id| id.name().cmp(name))
}

fn lift_value(value: v9::Value) -> Value {
    match value {
        v9::Value::Undefined => Value::Undefined,
        v9::Value::NumberBits(bits) => Value::NumberBits(bits),
        v9::Value::String(string) => Value::String(string),
        v9::Value::Object(id) => Value::Object(Id::from_v9(id)),
        v9::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_object(id: v9::Id) -> Object {
    let old = v9::object(id);
    let own = old
        .own
        .iter()
        .map(|entry| OwnProperty {
            key: entry.key,
            enumerable: entry.enumerable,
            configurable: entry.configurable,
            property: match entry.property {
                v9::Property::Data { value, writable } => Property::Data {
                    value: lift_value(value),
                    writable,
                },
                v9::Property::Accessor { get, set } => Property::Accessor {
                    get: get.map(Id::from_v9),
                    set: set.map(Id::from_v9),
                },
            },
        })
        .collect::<Box<[_]>>();
    Object {
        prototype: old.prototype.map(Id::from_v9),
        call: old.call,
        construct: old.construct,
        extensible: old.extensible,
        own: Box::leak(own),
    }
}

const fn data(key: &'static str, value: Value) -> OwnProperty {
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

const fn edge(key: &'static str, target: Scalar) -> OwnProperty {
    data(key, Value::Object(target.id()))
}

const fn bits(key: &'static str, value: u64) -> OwnProperty {
    data(key, Value::NumberBits(value))
}

const fn name(value: &'static str) -> OwnProperty {
    data("name", Value::String(value))
}

const LENGTH_ZERO: OwnProperty = bits("length", 0);
const LENGTH_ONE: OwnProperty = bits("length", 0x3ff0_0000_0000_0000);

// req: INTRINSIC-V10-SHAPE-1
fn scalar_object(scalar: Scalar, function_prototype: Id, object_prototype: Id) -> Object {
    let own: &'static [OwnProperty] = match scalar {
        Boolean => {
            const {
                &[
                    LENGTH_ONE,
                    name("Boolean"),
                    edge("prototype", BooleanPrototype),
                ]
            }
        }
        BooleanPrototype => {
            const {
                &[
                    edge("constructor", Boolean),
                    edge("toString", BooleanToString),
                    edge("valueOf", BooleanValueOf),
                ]
            }
        }
        BooleanToString => const { &[LENGTH_ZERO, name("toString")] },
        BooleanValueOf => const { &[LENGTH_ZERO, name("valueOf")] },
        Number => {
            const {
                &[
                    LENGTH_ONE,
                    name("Number"),
                    bits("EPSILON", 0x3cb0_0000_0000_0000),
                    edge("isFinite", NumberIsFinite),
                    edge("isInteger", NumberIsInteger),
                    edge("isNaN", NumberIsNaN),
                    edge("isSafeInteger", NumberIsSafeInteger),
                    bits("MAX_SAFE_INTEGER", 0x433f_ffff_ffff_ffff),
                    bits("MAX_VALUE", 0x7fef_ffff_ffff_ffff),
                    bits("MIN_SAFE_INTEGER", 0xc33f_ffff_ffff_ffff),
                    bits("MIN_VALUE", 0x0000_0000_0000_0001),
                    bits("NaN", 0x7ff8_0000_0000_0000),
                    bits("NEGATIVE_INFINITY", 0xfff0_0000_0000_0000),
                    bits("POSITIVE_INFINITY", 0x7ff0_0000_0000_0000),
                    edge("prototype", NumberPrototype),
                ]
            }
        }
        NumberIsFinite => const { &[LENGTH_ONE, name("isFinite")] },
        NumberIsInteger => const { &[LENGTH_ONE, name("isInteger")] },
        NumberIsNaN => const { &[LENGTH_ONE, name("isNaN")] },
        NumberIsSafeInteger => const { &[LENGTH_ONE, name("isSafeInteger")] },
        NumberPrototype => {
            const {
                &[
                    edge("constructor", Number),
                    edge("toString", NumberToString),
                    edge("valueOf", NumberValueOf),
                ]
            }
        }
        NumberToString => const { &[LENGTH_ONE, name("toString")] },
        NumberValueOf => const { &[LENGTH_ZERO, name("valueOf")] },
    };
    let (prototype, call, construct) = match scalar {
        Boolean | Number => (function_prototype, Dispatch::Native, Dispatch::Native),
        BooleanPrototype | NumberPrototype => {
            (object_prototype, Dispatch::Absent, Dispatch::Absent)
        }
        _ => (function_prototype, Dispatch::Native, Dispatch::Absent),
    };
    Object {
        prototype: Some(prototype),
        call,
        construct,
        extensible: false,
        own,
    }
}

pub fn object(id: Id) -> &'static Object {
    static OBJECTS: OnceLock<Vec<Object>> = OnceLock::new();
    let table = OBJECTS.get_or_init(|| {
        let function_prototype = intrinsic("Function.prototype").expect("v9 Function.prototype");
        let object_prototype = intrinsic("Object.prototype").expect("v9 Object.prototype");
        objects()
            .iter()
            .map(|id| match id.0 {
                Identity::Predecessor(old) => lift_object(old),
                Identity::Scalar(scalar) => {
                    scalar_object(scalar, function_prototype, object_prototype)
                }
            })
            .collect()
    });
    &table[object_index(id.name()).expect("enumerated intrinsic")]
}

// req: INTRINSIC-V10-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    match id.0 {
        Identity::Scalar(BooleanPrototype) => Some(ScalarSlot::BooleanData(false)),
        Identity::Scalar(NumberPrototype) => Some(ScalarSlot::NumberData(0)),
        _ => None,
    }
}

fn matches_utf16(name: &str, input: &[u16]) -> bool {
    name.encode_utf16().eq(input.iter().copied())
}

pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|entry| match entry.key {
        Key::String(name) => matches_utf16(name, key),
        Key::Symbol(_) => false,
    })
}

pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| entry.key == Key::Symbol(key))
}

// req: INTRINSIC-V10-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    v9::symbols()
}

pub fn symbol(name: &str) -> Option<SymbolId> {
    v9::symbol(name)
}

fn scalar_global(scalar: Scalar) -> Global {
    Global {
        name: scalar.name(),
        value: GlobalValue::Static(Value::Object(scalar.id())),
        writable: false,
        enumerable: false,
        configurable: false,
    }
}

pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        let old = v9::initial_globals();
        let mut globals = Vec::with_capacity(old.len() + 2);
        for entry in old {
            match entry.name {
                "Compartment" => globals.push(scalar_global(Boolean)),
                "Object" => globals.push(scalar_global(Number)),
                _ => {}
            }
            let value = match entry.value {
                v9::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                v9::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                v9::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
            };
            globals.push(Global {
                name: entry.name,
                value,
                writable: entry.writable,
                enumerable: entry.enumerable,
                configurable: entry.configurable,
            });
        }
        globals
    })
}

pub fn is_protected(name: &[u16]) -> bool {
    matches_utf16(Boolean.name(), name)
        || matches_utf16(Number.name(), name)
        || v9::is_protected(name)
}
