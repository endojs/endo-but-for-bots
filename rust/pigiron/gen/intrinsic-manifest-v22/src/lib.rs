#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v21 as v21;
use std::sync::OnceLock;

// req: INTRINSIC-TA-SET-API-1
pub use v21::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-TA-SET-API-1
pub const PROFILE: &str = "locked-realm-bootstrap-v22";

// req: INTRINSIC-TA-SET-ID-1, INTRINSIC-TA-SET-SHAPE-1
const SET_NAME: &str = "TypedArray.prototype.set";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Predecessor(v21::Id),
    TypedArraySet,
}

// req: INTRINSIC-TA-SET-API-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

impl Id {
    // req: INTRINSIC-TA-SET-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Predecessor(id) => id.name(),
            Identity::TypedArraySet => SET_NAME,
        }
    }

    // req: INTRINSIC-TA-SET-API-1
    pub fn from_v21(id: v21::Id) -> Self {
        Self(Identity::Predecessor(id))
    }

    // req: INTRINSIC-TA-SET-API-1
    pub fn as_v21(self) -> Option<v21::Id> {
        match self.0 {
            Identity::Predecessor(id) => Some(id),
            Identity::TypedArraySet => None,
        }
    }
}

// req: INTRINSIC-TA-SET-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

// req: INTRINSIC-TA-SET-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

// req: INTRINSIC-TA-SET-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

// req: INTRINSIC-TA-SET-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

// req: INTRINSIC-TA-SET-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

// req: INTRINSIC-TA-SET-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

// req: INTRINSIC-TA-SET-ID-1
fn lift_value(value: v21::Value) -> Value {
    match value {
        v21::Value::Undefined => Value::Undefined,
        v21::Value::NumberBits(bits) => Value::NumberBits(bits),
        v21::Value::String(string) => Value::String(string),
        v21::Value::Object(id) => Value::Object(Id::from_v21(id)),
        v21::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-TA-SET-ID-1
fn lift_own(own: &v21::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v21::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v21::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v21),
            set: set.map(Id::from_v21),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

// req: INTRINSIC-TA-SET-ID-1
fn lift_global(global: &v21::Global) -> Global {
    let value = match global.value {
        v21::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v21::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v21::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: global.name,
        value,
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

// req: INTRINSIC-TA-SET-SHAPE-1
const fn frozen_data(key: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-TA-SET-SHAPE-1
static SET_OWN: [OwnProperty; 2] = [
    frozen_data("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
    frozen_data("name", Value::String("set")),
];

// req: INTRINSIC-TA-SET-ID-1, INTRINSIC-TA-SET-SHAPE-1
fn lift_object(id: v21::Id) -> Object {
    let original = v21::object(id);
    let mut own: Vec<_> = original.own.iter().map(lift_own).collect();
    if id.name() == "TypedArray.prototype" {
        let subarray = own
            .iter()
            .position(|entry| entry.key == Key::String("subarray"))
            .expect("v21 TypedArray.prototype has subarray");
        own.insert(
            subarray,
            frozen_data("set", Value::Object(Id(Identity::TypedArraySet))),
        );
    }
    Object {
        prototype: original.prototype.map(Id::from_v21),
        call: original.call,
        construct: original.construct,
        extensible: original.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

struct Manifest {
    ids: Box<[Id]>,
    objects: Box<[Object]>,
    globals: Box<[Global]>,
}

// req: INTRINSIC-TA-SET-ID-1, INTRINSIC-TA-SET-SHAPE-1
fn manifest() -> &'static Manifest {
    static MANIFEST: OnceLock<Manifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        // Reserve the complete set of identities before building any edges.
        let mut ids: Vec<_> = v21::objects().iter().copied().map(Id::from_v21).collect();
        ids.push(Id(Identity::TypedArraySet));
        ids.sort_unstable_by_key(|id| id.name());

        let objects = ids
            .iter()
            .map(|id| match id.0 {
                Identity::Predecessor(original) => lift_object(original),
                Identity::TypedArraySet => Object {
                    prototype: Some(Id::from_v21(
                        v21::intrinsic("Function.prototype").expect("v21 Function.prototype"),
                    )),
                    call: Dispatch::Native,
                    construct: Dispatch::Absent,
                    extensible: false,
                    own: &SET_OWN,
                },
            })
            .collect();

        Manifest {
            ids: ids.into_boxed_slice(),
            objects,
            globals: v21::initial_globals().iter().map(lift_global).collect(),
        }
    })
}

impl Manifest {
    fn find(&self, name: &str) -> Result<usize, usize> {
        self.ids.binary_search_by(|id| id.name().cmp(name))
    }
}

// req: INTRINSIC-TA-SET-ID-1
pub fn objects() -> &'static [Id] {
    &manifest().ids
}

// req: INTRINSIC-TA-SET-API-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let manifest = manifest();
    manifest.find(name).ok().map(|index| manifest.ids[index])
}

// req: INTRINSIC-TA-SET-API-1
pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    let index = manifest
        .find(id.name())
        .expect("reserved intrinsic identity");
    &manifest.objects[index]
}

// req: INTRINSIC-TA-SET-API-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|entry| {
        matches!(entry.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied()))
    })
}

// req: INTRINSIC-TA-SET-API-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| entry.key == Key::Symbol(key))
}

// req: INTRINSIC-TA-SET-ID-1, INTRINSIC-TA-SET-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v21().and_then(v21::scalar_slot)
}

// req: INTRINSIC-TA-SET-ID-1
pub fn initial_globals() -> &'static [Global] {
    &manifest().globals
}

// req: INTRINSIC-TA-SET-ID-1
pub fn is_protected(name: &[u16]) -> bool {
    v21::is_protected(name)
}
