#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v23 as v23;

// req: INTRINSIC-FROM-CODE-POINT-QUERY-1, INTRINSIC-FROM-CODE-POINT-GLOBALS-1
pub use v23::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-FROM-CODE-POINT-QUERY-1
pub const PROFILE: &str = "locked-realm-bootstrap-v24";

// req: INTRINSIC-FROM-CODE-POINT-LIFT-1, INTRINSIC-FROM-CODE-POINT-QUERY-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v23::Id),
    FromCodePoint,
}

impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::FromCodePoint => "String.fromCodePoint",
        }
    }

    pub fn from_v23(id: v23::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    pub fn as_v23(self) -> Option<v23::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::FromCodePoint => None,
        }
    }
}

// req: INTRINSIC-FROM-CODE-POINT-QUERY-1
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

// req: INTRINSIC-FROM-CODE-POINT-ID-1
const FROM_CODE_POINT: Id = Id(Identity::FromCodePoint);

// req: INTRINSIC-FROM-CODE-POINT-SHAPE-1
fn from_code_point_object(function_prototype: Id) -> Object {
    const OWN: [OwnProperty; 2] = [
        locked_data("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
        locked_data("name", Value::String("fromCodePoint")),
    ];
    Object {
        prototype: Some(function_prototype),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: &OWN,
    }
}

const fn locked_data(key: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-FROM-CODE-POINT-LIFT-1
fn lift_value(value: v23::Value) -> Value {
    match value {
        v23::Value::Undefined => Value::Undefined,
        v23::Value::NumberBits(bits) => Value::NumberBits(bits),
        v23::Value::String(text) => Value::String(text),
        v23::Value::Object(id) => Value::Object(Id::from_v23(id)),
        v23::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_own(descriptor: &v23::OwnProperty) -> OwnProperty {
    let property = match descriptor.property {
        v23::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v23::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v23),
            set: set.map(Id::from_v23),
        },
    };
    OwnProperty {
        key: descriptor.key,
        enumerable: descriptor.enumerable,
        configurable: descriptor.configurable,
        property,
    }
}

// req: INTRINSIC-FROM-CODE-POINT-GLOBALS-1
fn lift_global(global: &v23::Global) -> Global {
    let value = match global.value {
        v23::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v23::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v23::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: global.name,
        value,
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

fn lift_object(id: v23::Id) -> Object {
    let inherited = v23::object(id);
    let mut own: Vec<_> = inherited.own.iter().map(lift_own).collect();
    // req: INTRINSIC-FROM-CODE-POINT-SHAPE-1
    if id.name() == "String" {
        own.push(locked_data("fromCodePoint", Value::Object(FROM_CODE_POINT)));
    }
    Object {
        prototype: inherited.prototype.map(Id::from_v23),
        call: inherited.call,
        construct: inherited.construct,
        extensible: inherited.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

struct Manifest {
    ids: Box<[Id]>,
    objects: Box<[Object]>,
    globals: Box<[Global]>,
}

impl Manifest {
    fn index(&self, name: &str) -> Option<usize> {
        self.ids.binary_search_by(|id| id.name().cmp(name)).ok()
    }
}

// req: INTRINSIC-FROM-CODE-POINT-ID-1, INTRINSIC-FROM-CODE-POINT-LIFT-1
fn manifest() -> &'static Manifest {
    static MANIFEST: OnceLock<Manifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        let mut ids: Vec<_> = v23::objects()
            .iter()
            .copied()
            .map(Id::from_v23)
            .chain(std::iter::once(FROM_CODE_POINT))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());

        let function_prototype =
            Id::from_v23(v23::intrinsic("Function.prototype").expect("v23 Function.prototype"));
        let objects = ids
            .iter()
            .map(|id| match id.0 {
                Identity::Inherited(id) => lift_object(id),
                Identity::FromCodePoint => from_code_point_object(function_prototype),
            })
            .collect();

        Manifest {
            ids: ids.into_boxed_slice(),
            objects,
            globals: v23::initial_globals().iter().map(lift_global).collect(),
        }
    })
}

// req: INTRINSIC-FROM-CODE-POINT-QUERY-1
pub fn objects() -> &'static [Id] {
    &manifest().ids
}

pub fn intrinsic(name: &str) -> Option<Id> {
    let manifest = manifest();
    manifest.index(name).map(|index| manifest.ids[index])
}

pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    let index = manifest
        .index(id.name())
        .expect("reserved manifest identity");
    &manifest.objects[index]
}

pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |descriptor| matches!(descriptor.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| descriptor.key == Key::Symbol(key))
}

// req: INTRINSIC-FROM-CODE-POINT-LIFT-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v23().and_then(v23::scalar_slot)
}

pub fn initial_globals() -> &'static [Global] {
    &manifest().globals
}

// req: INTRINSIC-FROM-CODE-POINT-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v23::is_protected(name)
}
