#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::LazyLock;

use pigiron_intrinsic_manifest_v29 as v29;

// req: INTRINSIC-OBJENUM-QUERY-1
pub use v29::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-OBJENUM-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v30";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v29::Id),
    ObjectEntries,
    ObjectValues,
}

// req: INTRINSIC-OBJENUM-LIFT-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

const ENTRIES: Id = Id(Identity::ObjectEntries);
const VALUES: Id = Id(Identity::ObjectValues);

impl Id {
    // req: INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::ObjectEntries => "Object.entries",
            Identity::ObjectValues => "Object.values",
        }
    }

    // req: INTRINSIC-OBJENUM-LIFT-1
    pub fn from_v29(id: v29::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    // req: INTRINSIC-OBJENUM-LIFT-1
    pub fn as_v29(self) -> Option<v29::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::ObjectEntries | Identity::ObjectValues => None,
        }
    }
}

// req: INTRINSIC-OBJENUM-EQUALITY-1
// The six manifest record and value types use derived structural equality.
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

// req: INTRINSIC-OBJENUM-ID-1
static IDS: LazyLock<Box<[Id]>> = LazyLock::new(|| {
    let mut ids: Vec<_> = v29::objects()
        .iter()
        .copied()
        .map(Id::from_v29)
        .chain([ENTRIES, VALUES])
        .collect();
    ids.sort_unstable_by_key(|id| id.name());
    ids.into_boxed_slice()
});

// req: INTRINSIC-OBJENUM-ID-1
pub fn objects() -> &'static [Id] {
    &IDS
}

// req: INTRINSIC-OBJENUM-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let index = objects().binary_search_by_key(&name, |id| id.name()).ok()?;
    Some(objects()[index])
}

// req: INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-GLOBALS-1
fn lift_value(value: v29::Value) -> Value {
    match value {
        v29::Value::Undefined => Value::Undefined,
        v29::Value::NumberBits(bits) => Value::NumberBits(bits),
        v29::Value::String(text) => Value::String(text),
        v29::Value::Object(id) => Value::Object(Id::from_v29(id)),
        v29::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-OBJENUM-GRAPH-1
fn lift_own(row: &v29::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property: match row.property {
            v29::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v29::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v29),
                set: set.map(Id::from_v29),
            },
        },
    }
}

// req: INTRINSIC-OBJENUM-OBJECT-1, INTRINSIC-OBJENUM-METHOD-1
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

// req: INTRINSIC-OBJENUM-GRAPH-1
fn lift_object(id: v29::Id) -> Object {
    let original = v29::object(id);
    let is_object_constructor = id.name() == "Object";
    let mut own =
        Vec::with_capacity(original.own.len() + if is_object_constructor { 2 } else { 0 });
    for row in original.own {
        own.push(lift_own(row));
        // req: INTRINSIC-OBJENUM-OBJECT-1
        if is_object_constructor {
            match row.key {
                Key::String("defineProperty") => {
                    own.push(frozen_data("entries", Value::Object(ENTRIES)));
                }
                Key::String("setPrototypeOf") => {
                    own.push(frozen_data("values", Value::Object(VALUES)));
                }
                _ => {}
            }
        }
    }
    Object {
        prototype: original.prototype.map(Id::from_v29),
        call: original.call,
        construct: original.construct,
        extensible: original.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-OBJENUM-METHOD-1
fn enumeration_method(name: &'static str) -> Object {
    Object {
        prototype: Some(intrinsic("Function.prototype").expect("inherited Function.prototype")),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: Box::leak(Box::new([
            frozen_data("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
            frozen_data("name", Value::String(name)),
        ])),
    }
}

// req: INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-METHOD-1
static GRAPH: LazyLock<HashMap<Id, Object>> = LazyLock::new(|| {
    objects()
        .iter()
        .copied()
        .map(|id| {
            let record = match id.0 {
                Identity::Inherited(original) => lift_object(original),
                Identity::ObjectEntries => enumeration_method("entries"),
                Identity::ObjectValues => enumeration_method("values"),
            };
            (id, record)
        })
        .collect()
});

// req: INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-METHOD-1
pub fn object(id: Id) -> &'static Object {
    &GRAPH[&id]
}

// req: INTRINSIC-OBJENUM-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-OBJENUM-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-METHOD-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v29().and_then(v29::scalar_slot)
}

// req: INTRINSIC-OBJENUM-GLOBALS-1
static GLOBALS: LazyLock<Box<[Global]>> = LazyLock::new(|| {
    v29::initial_globals()
        .iter()
        .map(|recipe| Global {
            name: recipe.name,
            value: match recipe.value {
                v29::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                v29::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                v29::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
            },
            writable: recipe.writable,
            enumerable: recipe.enumerable,
            configurable: recipe.configurable,
        })
        .collect()
});

// req: INTRINSIC-OBJENUM-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    &GLOBALS
}

// req: INTRINSIC-OBJENUM-PROTECT-1
pub fn is_protected(name: &[u16]) -> bool {
    v29::is_protected(name)
}
