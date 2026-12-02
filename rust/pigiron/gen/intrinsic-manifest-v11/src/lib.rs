#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v10 as v10;
pub use v10::{Dispatch, Key, ScalarSlot, SymbolId};

pub const PROFILE: &str = "locked-realm-bootstrap-v11";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(&'static str);

// req: INTRINSIC-V11-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        self.0
    }

    pub fn from_v10(id: v10::Id) -> Self {
        Self(id.name())
    }

    pub fn as_v10(self) -> Option<v10::Id> {
        v10::intrinsic(self.name())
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

const SET: Id = Id("Set");
const SET_PROTOTYPE: Id = Id("Set.prototype");
const SET_ITERATOR_PROTOTYPE: Id = Id("SetIteratorPrototype");
const SPECIES: Id = Id("Set.get [@@species]");
const ADD: Id = Id("Set.prototype.add");
const CLEAR: Id = Id("Set.prototype.clear");
const DELETE: Id = Id("Set.prototype.delete");
const ENTRIES: Id = Id("Set.prototype.entries");
const FOR_EACH: Id = Id("Set.prototype.forEach");
const HAS: Id = Id("Set.prototype.has");
const SIZE: Id = Id("Set.prototype.get size");
const VALUES: Id = Id("Set.prototype.values");
const NEXT: Id = Id("SetIteratorPrototype.next");

fn lift_value(value: v10::Value) -> Value {
    match value {
        v10::Value::Undefined => Value::Undefined,
        v10::Value::NumberBits(bits) => Value::NumberBits(bits),
        v10::Value::String(text) => Value::String(text),
        v10::Value::Object(id) => Value::Object(Id::from_v10(id)),
        v10::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V11-SHAPE-1
fn lift_object(id: v10::Id) -> Object {
    let prior = v10::object(id);
    Object {
        prototype: prior.prototype.map(Id::from_v10),
        call: prior.call,
        construct: prior.construct,
        extensible: prior.extensible,
        own: Box::leak(
            prior
                .own
                .iter()
                .map(|own| OwnProperty {
                    key: own.key,
                    enumerable: own.enumerable,
                    configurable: own.configurable,
                    property: match own.property {
                        v10::Property::Data { value, writable } => Property::Data {
                            value: lift_value(value),
                            writable,
                        },
                        v10::Property::Accessor { get, set } => Property::Accessor {
                            get: get.map(Id::from_v10),
                            set: set.map(Id::from_v10),
                        },
                    },
                })
                .collect(),
        ),
    }
}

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

const fn data(key: &'static str, value: Value) -> OwnProperty {
    frozen_data(Key::String(key), value)
}

const fn getter(key: Key, id: Id) -> OwnProperty {
    OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Accessor {
            get: Some(id),
            set: None,
        },
    }
}

fn inherited_id(name: &str) -> Id {
    Id::from_v10(v10::intrinsic(name).expect("v10 defines the prototype"))
}

fn symbol_key(name: &str) -> Key {
    Key::Symbol(v10::symbol(name).expect("v10 defines the well-known symbol"))
}

fn locked(prototype: Id, call: Dispatch, construct: Dispatch, own: Box<[OwnProperty]>) -> Object {
    Object {
        prototype: Some(prototype),
        call,
        construct,
        extensible: false,
        own: Box::leak(own),
    }
}

// req: INTRINSIC-V11-SHAPE-1
fn set_objects() -> impl Iterator<Item = (Id, Object)> {
    let function_prototype = inherited_id("Function.prototype");
    let object_prototype = inherited_id("Object.prototype");
    let iterator_prototype = inherited_id("Iterator.prototype");
    let tag = symbol_key("toStringTag");
    let shells = [
        (
            SET,
            locked(
                function_prototype,
                Dispatch::Native,
                Dispatch::Native,
                Box::new([
                    data("length", Value::NumberBits(0.0_f64.to_bits())),
                    data("name", Value::String("Set")),
                    data("prototype", Value::Object(SET_PROTOTYPE)),
                    getter(symbol_key("species"), SPECIES),
                ]),
            ),
        ),
        (
            SET_PROTOTYPE,
            locked(
                object_prototype,
                Dispatch::Absent,
                Dispatch::Absent,
                Box::new([
                    data("constructor", Value::Object(SET)),
                    data("add", Value::Object(ADD)),
                    data("clear", Value::Object(CLEAR)),
                    data("delete", Value::Object(DELETE)),
                    data("entries", Value::Object(ENTRIES)),
                    data("forEach", Value::Object(FOR_EACH)),
                    data("has", Value::Object(HAS)),
                    data("keys", Value::Object(VALUES)),
                    getter(Key::String("size"), SIZE),
                    data("values", Value::Object(VALUES)),
                    frozen_data(symbol_key("iterator"), Value::Object(VALUES)),
                    frozen_data(tag, Value::String("Set")),
                ]),
            ),
        ),
        (
            SET_ITERATOR_PROTOTYPE,
            locked(
                iterator_prototype,
                Dispatch::Absent,
                Dispatch::Absent,
                Box::new([
                    data("next", Value::Object(NEXT)),
                    frozen_data(tag, Value::String("Set Iterator")),
                ]),
            ),
        ),
    ];
    let functions = [
        (SPECIES, "get [Symbol.species]", 0.0_f64),
        (ADD, "add", 1.0),
        (CLEAR, "clear", 0.0),
        (DELETE, "delete", 1.0),
        (ENTRIES, "entries", 0.0),
        (FOR_EACH, "forEach", 1.0),
        (HAS, "has", 1.0),
        (SIZE, "get size", 0.0),
        (VALUES, "values", 0.0),
        (NEXT, "next", 0.0),
    ];
    shells
        .into_iter()
        .chain(functions.into_iter().map(move |(id, name, length)| {
            (
                id,
                locked(
                    function_prototype,
                    Dispatch::Native,
                    Dispatch::Absent,
                    Box::new([
                        data("length", Value::NumberBits(length.to_bits())),
                        data("name", Value::String(name)),
                    ]),
                ),
            )
        }))
}

// req: INTRINSIC-V11-ID-1, INTRINSIC-V11-SHAPE-1
fn catalog() -> &'static BTreeMap<&'static str, (Id, Object)> {
    static CATALOG: OnceLock<BTreeMap<&'static str, (Id, Object)>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        v10::objects()
            .iter()
            .copied()
            .map(|prior| (Id::from_v10(prior), lift_object(prior)))
            .chain(set_objects())
            .map(|(id, object)| (id.name(), (id, object)))
            .collect()
    })
}

// req: INTRINSIC-V11-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| catalog().values().map(|(id, _)| *id).collect())
}

// req: INTRINSIC-V11-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    catalog().get(name).map(|(id, _)| *id)
}

pub fn object(id: Id) -> &'static Object {
    &catalog()[id.name()].1
}

// req: INTRINSIC-V11-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v10().and_then(v10::scalar_slot)
}

fn exact_utf16(text: &str, units: &[u16]) -> bool {
    text.encode_utf16().eq(units.iter().copied())
}

// req: INTRINSIC-V11-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|own| matches!(own.key, Key::String(text) if exact_utf16(text, key)))
}

// req: INTRINSIC-V11-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|own| own.key == Key::Symbol(key))
}

pub fn symbols() -> &'static [SymbolId] {
    v10::symbols()
}

pub fn symbol(name: &str) -> Option<SymbolId> {
    v10::symbol(name)
}

fn lift_global(prior: &v10::Global) -> Global {
    Global {
        name: prior.name,
        value: match prior.value {
            v10::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v10::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v10::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: prior.writable,
        enumerable: prior.enumerable,
        configurable: prior.configurable,
    }
}

// req: INTRINSIC-V11-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        let mut globals: Vec<_> = v10::initial_globals().iter().map(lift_global).collect();
        let string = globals
            .iter()
            .position(|global| global.name == "String")
            .expect("v10 installs String");
        globals.insert(
            string,
            Global {
                name: SET.name(),
                value: GlobalValue::Static(Value::Object(SET)),
                writable: false,
                enumerable: false,
                configurable: false,
            },
        );
        globals
    })
}

// req: INTRINSIC-V11-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    exact_utf16(SET.name(), name) || v10::is_protected(name)
}
