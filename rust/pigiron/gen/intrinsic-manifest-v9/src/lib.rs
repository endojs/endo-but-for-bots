#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v8 as v8;
use std::sync::Mutex;

pub use v8::{Dispatch, Key, SymbolId};

// req: INTRINSIC-V9-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Option<v8::Id>);

const MATH_POW: Id = Id(None);

impl Id {
    // req: INTRINSIC-V9-ID-1
    pub fn name(self) -> &'static str {
        match self.as_v8() {
            Some(id) => id.name(),
            None => "Math.pow",
        }
    }

    // req: INTRINSIC-V9-ID-1
    pub fn from_v8(id: v8::Id) -> Self {
        Self(Some(id))
    }

    // req: INTRINSIC-V9-ID-1
    pub fn as_v8(self) -> Option<v8::Id> {
        self.0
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

pub const PROFILE: &str = "locked-realm-bootstrap-v9";

struct Manifest {
    ids: Vec<Id>,
    rows: Vec<Object>,
    globals: Vec<Global>,
}

// req: INTRINSIC-V9-GRAPH-1
fn lift_value(value: v8::Value) -> Value {
    match value {
        v8::Value::Undefined => Value::Undefined,
        v8::Value::NumberBits(bits) => Value::NumberBits(bits),
        v8::Value::String(string) => Value::String(string),
        v8::Value::Object(id) => Value::Object(Id::from_v8(id)),
        v8::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-V9-GRAPH-1
fn lift_property(property: &v8::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: property.key,
        enumerable: property.enumerable,
        configurable: property.configurable,
        property: match property.property {
            v8::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v8::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v8),
                set: set.map(Id::from_v8),
            },
        },
    }
}

// req: INTRINSIC-V9-SHAPE-1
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

// req: INTRINSIC-V9-GRAPH-1
fn lift_object(id: v8::Id) -> Object {
    let predecessor = v8::object(id);
    let mut own: Vec<_> = predecessor.own.iter().map(lift_property).collect();

    // req: INTRINSIC-V9-SHAPE-1
    if id.name() == "Math" {
        let index = own
            .iter()
            .position(|property| property.key == Key::String("round"))
            .expect("v8 Math has an own round property");
        own.insert(index, frozen("pow", Value::Object(MATH_POW)));
    }

    Object {
        prototype: predecessor.prototype.map(Id::from_v8),
        call: predecessor.call,
        construct: predecessor.construct,
        extensible: predecessor.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-V9-SHAPE-1
fn math_pow() -> Object {
    static OWN: [OwnProperty; 2] = [
        frozen("length", Value::NumberBits(0x4000000000000000)),
        frozen("name", Value::String("pow")),
    ];

    Object {
        prototype: intrinsic("Function.prototype"),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: &OWN,
    }
}

// req: INTRINSIC-V9-GLOBALS-1
fn lift_global(global: &v8::Global) -> Global {
    Global {
        name: global.name,
        value: match global.value {
            v8::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v8::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v8::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

fn build_manifest() -> Manifest {
    // req: INTRINSIC-V9-ID-1
    let mut ids: Vec<_> = v8::objects().iter().copied().map(Id::from_v8).collect();
    let index = ids.partition_point(|id| id.name().as_bytes() < MATH_POW.name().as_bytes());
    ids.insert(index, MATH_POW);

    // req: INTRINSIC-V9-GRAPH-1
    let rows = ids
        .iter()
        .map(|id| match id.as_v8() {
            Some(predecessor) => lift_object(predecessor),
            None => math_pow(),
        })
        .collect();

    // req: INTRINSIC-V9-GLOBALS-1
    let globals = v8::initial_globals().iter().map(lift_global).collect();
    Manifest { ids, rows, globals }
}

// req: INTRINSIC-V9-HOST-1
fn manifest() -> &'static Manifest {
    // Publish one immutable table with a process lifetime. The mutex and
    // initialization require neither randomized hashing nor timed waits.
    static MANIFEST: Mutex<Option<&'static Manifest>> = Mutex::new(None);
    MANIFEST
        .lock()
        .expect("manifest initialization lock")
        .get_or_insert_with(|| Box::leak(Box::new(build_manifest())))
}

// req: INTRINSIC-V9-ID-1
pub fn objects() -> &'static [Id] {
    &manifest().ids
}

// req: INTRINSIC-V9-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    if name.as_bytes() == MATH_POW.name().as_bytes() {
        Some(MATH_POW)
    } else {
        v8::intrinsic(name).map(Id::from_v8)
    }
}

// req: INTRINSIC-V9-GRAPH-1
pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    let index = manifest
        .ids
        .binary_search_by(|candidate| candidate.name().as_bytes().cmp(id.name().as_bytes()))
        .expect("intrinsic identity belongs to the manifest");
    &manifest.rows[index]
}

// req: INTRINSIC-V9-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|property| match property.key {
        Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-V9-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|property| property.key == Key::Symbol(key))
}

// req: INTRINSIC-V9-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    v8::symbols()
}

// req: INTRINSIC-V9-GLOBALS-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    v8::symbol(name)
}

// req: INTRINSIC-V9-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    &manifest().globals
}

// req: INTRINSIC-V9-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v8::is_protected(name)
}
