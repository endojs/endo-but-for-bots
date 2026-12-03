#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v25 as v25;

// req: INTRINSIC-BIGINT-OBJECT-QUERY-1, INTRINSIC-BIGINT-OBJECT-GLOBALS-1
pub use v25::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-BIGINT-OBJECT-QUERY-1
pub const PROFILE: &str = "locked-realm-bootstrap-v26";

// req: INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-LIFT-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Prior(v25::Id),
    BigInt,
    AsIntN,
    AsUintN,
    Prototype,
    ToLocaleString,
    ToString,
    ValueOf,
}

use Identity::{AsIntN, AsUintN, BigInt, Prior, Prototype, ToLocaleString, ToString, ValueOf};

impl Id {
    // req: INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-LIFT-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Prior(id) => id.name(),
            BigInt => "BigInt",
            AsIntN => "BigInt.asIntN",
            AsUintN => "BigInt.asUintN",
            Prototype => "BigInt.prototype",
            ToLocaleString => "BigInt.prototype.toLocaleString",
            ToString => "BigInt.prototype.toString",
            ValueOf => "BigInt.prototype.valueOf",
        }
    }

    // req: INTRINSIC-BIGINT-OBJECT-LIFT-1
    pub fn from_v25(id: v25::Id) -> Self {
        Self(Prior(id))
    }

    // req: INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-LIFT-1
    pub fn as_v25(self) -> Option<v25::Id> {
        match self.0 {
            Prior(id) => Some(id),
            _ => None,
        }
    }
}

// req: INTRINSIC-BIGINT-OBJECT-QUERY-1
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

struct Manifest {
    ids: Box<[Id]>,
    objects: Box<[Object]>,
    globals: Box<[Global]>,
}

impl Manifest {
    // req: INTRINSIC-BIGINT-OBJECT-QUERY-1
    fn index(&self, name: &str) -> Option<usize> {
        self.ids.binary_search_by_key(&name, |id| id.name()).ok()
    }
}

// req: INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-GLOBALS-1
fn manifest() -> &'static Manifest {
    static MANIFEST: OnceLock<Manifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        let mut ids: Vec<_> = v25::objects()
            .iter()
            .copied()
            .map(Id::from_v25)
            .chain([
                Id(BigInt),
                Id(AsIntN),
                Id(AsUintN),
                Id(Prototype),
                Id(ToLocaleString),
                Id(ToString),
                Id(ValueOf),
            ])
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        let objects = ids.iter().copied().map(build_object).collect();
        let mut globals = Vec::new();
        for entry in v25::initial_globals() {
            if entry.name == "Boolean" {
                globals.push(Global {
                    name: "BigInt",
                    value: GlobalValue::Static(Value::Object(Id(BigInt))),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                });
            }
            globals.push(lift_global(entry));
        }
        Manifest {
            ids: ids.into_boxed_slice(),
            objects,
            globals: globals.into_boxed_slice(),
        }
    })
}

// req: INTRINSIC-BIGINT-OBJECT-LIFT-1, INTRINSIC-BIGINT-OBJECT-GLOBALS-1
fn lift_value(value: v25::Value) -> Value {
    match value {
        v25::Value::Undefined => Value::Undefined,
        v25::Value::NumberBits(bits) => Value::NumberBits(bits),
        v25::Value::String(text) => Value::String(text),
        v25::Value::Object(id) => Value::Object(Id::from_v25(id)),
        v25::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-BIGINT-OBJECT-LIFT-1
fn lift_object(object: &v25::Object) -> Object {
    let own: Vec<_> = object
        .own
        .iter()
        .map(|entry| OwnProperty {
            key: entry.key,
            enumerable: entry.enumerable,
            configurable: entry.configurable,
            property: match entry.property {
                v25::Property::Data { value, writable } => Property::Data {
                    value: lift_value(value),
                    writable,
                },
                v25::Property::Accessor { get, set } => Property::Accessor {
                    get: get.map(Id::from_v25),
                    set: set.map(Id::from_v25),
                },
            },
        })
        .collect();
    Object {
        prototype: object.prototype.map(Id::from_v25),
        call: object.call,
        construct: object.construct,
        extensible: object.extensible,
        own: own.leak(),
    }
}

// req: INTRINSIC-BIGINT-OBJECT-GLOBALS-1
fn lift_global(global: &v25::Global) -> Global {
    Global {
        name: global.name,
        value: match global.value {
            v25::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v25::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v25::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

// req: INTRINSIC-BIGINT-OBJECT-SHAPE-1
const fn frozen(key: Key, value: Value) -> OwnProperty {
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

const fn field(key: &'static str, value: Value) -> OwnProperty {
    frozen(Key::String(key), value)
}

const fn edge(key: &'static str, id: Identity) -> OwnProperty {
    field(key, Value::Object(Id(id)))
}

const fn metadata(name: &'static str, length: u64) -> [OwnProperty; 2] {
    [
        field("length", Value::NumberBits(length)),
        field("name", Value::String(name)),
    ]
}

const ONE: u64 = 1.0_f64.to_bits();
const TWO: u64 = 2.0_f64.to_bits();

// req: INTRINSIC-BIGINT-OBJECT-SHAPE-1
fn build_object(id: Id) -> Object {
    let (prototype, call, construct, own): (_, _, _, &'static [OwnProperty]) = match id.0 {
        Prior(prior) => return lift_object(v25::object(prior)),
        BigInt => (
            "Function.prototype",
            Dispatch::Native,
            Dispatch::ThrowTypeError,
            const {
                &[
                    field("length", Value::NumberBits(ONE)),
                    field("name", Value::String("BigInt")),
                    edge("prototype", Prototype),
                    edge("asUintN", AsUintN),
                    edge("asIntN", AsIntN),
                ]
            },
        ),
        Prototype => (
            "Object.prototype",
            Dispatch::Absent,
            Dispatch::Absent,
            Box::leak(Box::new([
                edge("constructor", BigInt),
                edge("toLocaleString", ToLocaleString),
                edge("toString", ToString),
                edge("valueOf", ValueOf),
                frozen(
                    Key::Symbol(symbol("toStringTag").expect("inherited toStringTag symbol")),
                    Value::String("BigInt"),
                ),
            ])),
        ),
        method => {
            let own: &'static [OwnProperty] = match method {
                AsIntN => const { &metadata("asIntN", TWO) },
                AsUintN => const { &metadata("asUintN", TWO) },
                ToLocaleString => const { &metadata("toLocaleString", 0) },
                ToString => const { &metadata("toString", 0) },
                ValueOf => const { &metadata("valueOf", 0) },
                _ => unreachable!("only the five BigInt methods reach this branch"),
            };
            (
                "Function.prototype",
                Dispatch::Native,
                Dispatch::Absent,
                own,
            )
        }
    };
    Object {
        prototype: Some(Id::from_v25(
            v25::intrinsic(prototype).expect("inherited prototype"),
        )),
        call,
        construct,
        extensible: false,
        own,
    }
}

// req: INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-QUERY-1
pub fn objects() -> &'static [Id] {
    &manifest().ids
}

// req: INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-QUERY-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let manifest = manifest();
    manifest.index(name).map(|index| manifest.ids[index])
}

// req: INTRINSIC-BIGINT-OBJECT-QUERY-1
pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    &manifest.objects[manifest.index(id.name()).expect("registered intrinsic")]
}

// req: INTRINSIC-BIGINT-OBJECT-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |entry| matches!(entry.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-BIGINT-OBJECT-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| entry.key == Key::Symbol(key))
}

// req: INTRINSIC-BIGINT-OBJECT-LIFT-1, INTRINSIC-BIGINT-OBJECT-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v25().and_then(v25::scalar_slot)
}

// req: INTRINSIC-BIGINT-OBJECT-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    &manifest().globals
}

// req: INTRINSIC-BIGINT-OBJECT-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    "BigInt".encode_utf16().eq(name.iter().copied()) || v25::is_protected(name)
}
