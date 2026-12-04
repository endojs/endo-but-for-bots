#![forbid(unsafe_code)]

use std::{collections::HashMap, sync::LazyLock};

use pigiron_intrinsic_manifest_v32 as v32;

pub use v32::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v33";

// req: INTRINSIC-WEAK-IDS-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(IdKind);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum IdKind {
    Inherited(v32::Id),
    Added(&'static str),
}

impl Id {
    // req: INTRINSIC-WEAK-IDS-1
    pub fn name(self) -> &'static str {
        match self.0 {
            IdKind::Inherited(id) => id.name(),
            IdKind::Added(name) => name,
        }
    }

    // req: INTRINSIC-WEAK-IDS-1
    pub fn from_v32(id: v32::Id) -> Self {
        Self(IdKind::Inherited(id))
    }

    // req: INTRINSIC-WEAK-IDS-1
    pub fn as_v32(self) -> Option<v32::Id> {
        match self.0 {
            IdKind::Inherited(id) => Some(id),
            IdKind::Added(_) => None,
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

const WEAK_MAP: Id = added("WeakMap");
const WEAK_MAP_PROTOTYPE: Id = added("WeakMap.prototype");
const MAP_DELETE: Id = added("WeakMap.prototype.delete");
const MAP_GET: Id = added("WeakMap.prototype.get");
const MAP_HAS: Id = added("WeakMap.prototype.has");
const MAP_SET: Id = added("WeakMap.prototype.set");
const WEAK_SET: Id = added("WeakSet");
const WEAK_SET_PROTOTYPE: Id = added("WeakSet.prototype");
const SET_ADD: Id = added("WeakSet.prototype.add");
const SET_DELETE: Id = added("WeakSet.prototype.delete");
const SET_HAS: Id = added("WeakSet.prototype.has");

const fn added(name: &'static str) -> Id {
    Id(IdKind::Added(name))
}

// req: INTRINSIC-WEAK-IDS-1
const ADDED_IDS: &[Id] = &[
    WEAK_MAP,
    WEAK_MAP_PROTOTYPE,
    MAP_DELETE,
    MAP_GET,
    MAP_HAS,
    MAP_SET,
    WEAK_SET,
    WEAK_SET_PROTOTYPE,
    SET_ADD,
    SET_DELETE,
    SET_HAS,
];

// req: INTRINSIC-WEAK-IDS-1
static IDS: LazyLock<Vec<Id>> = LazyLock::new(|| {
    let mut ids: Vec<Id> = v32::objects().iter().copied().map(Id::from_v32).collect();
    ids.extend_from_slice(ADDED_IDS);
    ids.sort_unstable_by_key(|id| id.name());
    ids
});

// req: INTRINSIC-WEAK-IDS-1
pub fn objects() -> &'static [Id] {
    &IDS
}

// req: INTRINSIC-WEAK-IDS-1
pub fn intrinsic(name: &str) -> Option<Id> {
    objects()
        .binary_search_by(|id| id.name().cmp(name))
        .ok()
        .map(|index| IDS[index])
}

// req: INTRINSIC-WEAK-LIFT-1
fn lift_value(value: v32::Value) -> Value {
    match value {
        v32::Value::Undefined => Value::Undefined,
        v32::Value::NumberBits(bits) => Value::NumberBits(bits),
        v32::Value::String(text) => Value::String(text),
        v32::Value::Object(id) => Value::Object(Id::from_v32(id)),
        v32::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-WEAK-LIFT-1
fn lift_own(row: &v32::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v32::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v32::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v32),
            set: set.map(Id::from_v32),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

// req: INTRINSIC-WEAK-LIFT-1
static INHERITED_OBJECTS: LazyLock<HashMap<v32::Id, Object>> = LazyLock::new(|| {
    v32::objects()
        .iter()
        .copied()
        .map(|id| {
            let original = v32::object(id);
            let own = original.own.iter().map(lift_own).collect::<Box<[_]>>();
            // Each immutable slice is published for the lifetime of the process.
            let object = Object {
                prototype: original.prototype.map(Id::from_v32),
                call: original.call,
                construct: original.construct,
                extensible: original.extensible,
                own: Box::leak(own),
            };
            (id, object)
        })
        .collect()
});

// req: INTRINSIC-WEAK-SHAPE-1
const fn fixed_data(key: Key, value: Value) -> OwnProperty {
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

const fn string_data(key: &'static str, value: Value) -> OwnProperty {
    fixed_data(Key::String(key), value)
}

const fn length(value: f64) -> OwnProperty {
    string_data("length", Value::NumberBits(value.to_bits()))
}

const fn name(value: &'static str) -> OwnProperty {
    string_data("name", Value::String(value))
}

const fn link(key: &'static str, value: Id) -> OwnProperty {
    string_data(key, Value::Object(value))
}

fn tag(value: &'static str) -> OwnProperty {
    let key = symbol("toStringTag").expect("v32 toStringTag symbol");
    fixed_data(Key::Symbol(key), Value::String(value))
}

// req: INTRINSIC-WEAK-SHAPE-1
fn added_object(id: Id) -> Object {
    let (prototype, call, construct, own): (&str, Dispatch, Dispatch, &'static [OwnProperty]) =
        match id {
            WEAK_MAP => (
                "Function.prototype",
                Dispatch::Native,
                Dispatch::Native,
                const {
                    &[
                        length(0.0),
                        name("WeakMap"),
                        link("prototype", WEAK_MAP_PROTOTYPE),
                    ]
                },
            ),
            WEAK_SET => (
                "Function.prototype",
                Dispatch::Native,
                Dispatch::Native,
                const {
                    &[
                        length(0.0),
                        name("WeakSet"),
                        link("prototype", WEAK_SET_PROTOTYPE),
                    ]
                },
            ),
            WEAK_MAP_PROTOTYPE => (
                "Object.prototype",
                Dispatch::Absent,
                Dispatch::Absent,
                Box::leak(
                    vec![
                        link("constructor", WEAK_MAP),
                        link("delete", MAP_DELETE),
                        link("get", MAP_GET),
                        link("has", MAP_HAS),
                        link("set", MAP_SET),
                        tag("WeakMap"),
                    ]
                    .into_boxed_slice(),
                ),
            ),
            WEAK_SET_PROTOTYPE => (
                "Object.prototype",
                Dispatch::Absent,
                Dispatch::Absent,
                Box::leak(
                    vec![
                        link("constructor", WEAK_SET),
                        link("add", SET_ADD),
                        link("delete", SET_DELETE),
                        link("has", SET_HAS),
                        tag("WeakSet"),
                    ]
                    .into_boxed_slice(),
                ),
            ),
            MAP_DELETE | SET_DELETE => method(const { &[length(1.0), name("delete")] }),
            MAP_GET => method(const { &[length(1.0), name("get")] }),
            MAP_HAS | SET_HAS => method(const { &[length(1.0), name("has")] }),
            MAP_SET => method(const { &[length(2.0), name("set")] }),
            SET_ADD => method(const { &[length(1.0), name("add")] }),
            _ => unreachable!("added intrinsic must have a definition"),
        };
    Object {
        prototype: Some(Id::from_v32(
            v32::intrinsic(prototype).expect("v32 prototype"),
        )),
        call,
        construct,
        extensible: false,
        own,
    }
}

fn method(
    own: &'static [OwnProperty],
) -> (&'static str, Dispatch, Dispatch, &'static [OwnProperty]) {
    (
        "Function.prototype",
        Dispatch::Native,
        Dispatch::Absent,
        own,
    )
}

static ADDED_OBJECTS: LazyLock<HashMap<Id, Object>> = LazyLock::new(|| {
    ADDED_IDS
        .iter()
        .copied()
        .map(|id| (id, added_object(id)))
        .collect()
});

// req: INTRINSIC-WEAK-LIFT-1, INTRINSIC-WEAK-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    match id.0 {
        IdKind::Inherited(original) => &INHERITED_OBJECTS[&original],
        IdKind::Added(_) => &ADDED_OBJECTS[&id],
    }
}

// req: INTRINSIC-WEAK-LIFT-1, INTRINSIC-WEAK-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|row| match row.key {
        Key::String(text) => text.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-WEAK-LIFT-1, INTRINSIC-WEAK-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-WEAK-LIFT-1, INTRINSIC-WEAK-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v32().and_then(v32::scalar_slot)
}

// req: INTRINSIC-WEAK-LIFT-1
fn lift_global(row: &v32::Global) -> Global {
    let value = match row.value {
        v32::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v32::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v32::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: row.name,
        value,
        writable: row.writable,
        enumerable: row.enumerable,
        configurable: row.configurable,
    }
}

// req: INTRINSIC-WEAK-GLOBALS-1
const NEW_GLOBALS: &[Global] = &[global("WeakMap", WEAK_MAP), global("WeakSet", WEAK_SET)];

const fn global(name: &'static str, id: Id) -> Global {
    Global {
        name,
        value: GlobalValue::Static(Value::Object(id)),
        writable: false,
        enumerable: false,
        configurable: false,
    }
}

// req: INTRINSIC-WEAK-LIFT-1, INTRINSIC-WEAK-GLOBALS-1
static GLOBALS: LazyLock<Vec<Global>> = LazyLock::new(|| {
    let mut globals: Vec<Global> = v32::initial_globals().iter().map(lift_global).collect();
    globals.extend_from_slice(NEW_GLOBALS);
    globals
});

// req: INTRINSIC-WEAK-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    &GLOBALS
}

// req: INTRINSIC-WEAK-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v32::is_protected(name)
        || NEW_GLOBALS
            .iter()
            .any(|global| global.name.encode_utf16().eq(name.iter().copied()))
}
