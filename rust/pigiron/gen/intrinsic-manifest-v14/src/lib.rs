#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v13 as v13;

pub use v13::{Dispatch, Key, ScalarSlot, SymbolId};

// req: INTRINSIC-V14-SHAPE-1
pub use v13::{is_protected, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v14";

// req: INTRINSIC-V14-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Predecessor(v13::Id),
    AllSettled,
    Any,
}

impl Id {
    // req: INTRINSIC-V14-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Predecessor(id) => id.name(),
            Identity::AllSettled => "Promise.allSettled",
            Identity::Any => "Promise.any",
        }
    }

    // req: INTRINSIC-V14-ID-1
    pub fn from_v13(id: v13::Id) -> Self {
        Self(Identity::Predecessor(id))
    }

    // req: INTRINSIC-V14-ID-1
    pub fn as_v13(self) -> Option<v13::Id> {
        match self.0 {
            Identity::Predecessor(id) => Some(id),
            Identity::AllSettled | Identity::Any => None,
        }
    }
}

// req: INTRINSIC-V14-SHAPE-1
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

// req: INTRINSIC-V14-SHAPE-1
fn lift_value(value: v13::Value) -> Value {
    match value {
        v13::Value::Undefined => Value::Undefined,
        v13::Value::NumberBits(bits) => Value::NumberBits(bits),
        v13::Value::String(string) => Value::String(string),
        v13::Value::Object(id) => Value::Object(Id::from_v13(id)),
        v13::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-V14-SHAPE-1
fn lift_own_property(entry: &v13::OwnProperty) -> OwnProperty {
    let property = match entry.property {
        v13::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v13::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v13),
            set: set.map(Id::from_v13),
        },
    };
    OwnProperty {
        key: entry.key,
        enumerable: entry.enumerable,
        configurable: entry.configurable,
        property,
    }
}

// req: INTRINSIC-V14-SHAPE-1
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

const ALL_SETTLED: Id = Id(Identity::AllSettled);
const ANY: Id = Id(Identity::Any);

// req: INTRINSIC-V14-SHAPE-1
fn lift_object(id: v13::Id) -> Object {
    let predecessor = v13::object(id);
    let mut own: Vec<_> = predecessor.own.iter().map(lift_own_property).collect();
    if id.name() == "Promise" {
        let after_all = own
            .iter()
            .position(|entry| entry.key == Key::String("all"))
            .expect("v13 Promise has an own all property")
            + 1;
        own.splice(
            after_all..after_all,
            [
                frozen_data("allSettled", Value::Object(ALL_SETTLED)),
                frozen_data("any", Value::Object(ANY)),
            ],
        );
    }
    Object {
        prototype: predecessor.prototype.map(Id::from_v13),
        call: predecessor.call,
        construct: predecessor.construct,
        extensible: predecessor.extensible,
        // The public contract returns process-lifetime descriptor slices.
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-V14-SHAPE-1
fn promise_method(prototype: Id, own: &'static [OwnProperty]) -> Object {
    Object {
        prototype: Some(prototype),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own,
    }
}

struct Manifest {
    ids: Vec<Id>,
    objects: Vec<Object>,
    indices: BTreeMap<&'static str, usize>,
}

// req: INTRINSIC-V14-ID-1, INTRINSIC-V14-SHAPE-1
fn manifest() -> &'static Manifest {
    static MANIFEST: OnceLock<Manifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        let mut ids: Vec<_> = v13::objects().iter().copied().map(Id::from_v13).collect();
        ids.extend([ALL_SETTLED, ANY]);
        ids.sort_unstable_by_key(|id| id.name().as_bytes());

        let function_prototype =
            Id::from_v13(v13::intrinsic("Function.prototype").expect("v13 has Function.prototype"));
        const ALL_SETTLED_OWN: &[OwnProperty] = &[
            frozen_data("length", Value::NumberBits(0x3ff0000000000000)),
            frozen_data("name", Value::String("allSettled")),
        ];
        const ANY_OWN: &[OwnProperty] = &[
            frozen_data("length", Value::NumberBits(0x3ff0000000000000)),
            frozen_data("name", Value::String("any")),
        ];
        let objects = ids
            .iter()
            .map(|id| match id.0 {
                Identity::Predecessor(id) => lift_object(id),
                Identity::AllSettled => promise_method(function_prototype, ALL_SETTLED_OWN),
                Identity::Any => promise_method(function_prototype, ANY_OWN),
            })
            .collect();
        let indices = ids
            .iter()
            .enumerate()
            .map(|(index, id)| (id.name(), index))
            .collect();
        Manifest {
            ids,
            objects,
            indices,
        }
    })
}

// req: INTRINSIC-V14-ID-1
pub fn objects() -> &'static [Id] {
    &manifest().ids
}

// req: INTRINSIC-V14-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let manifest = manifest();
    manifest.indices.get(name).map(|&index| manifest.ids[index])
}

// req: INTRINSIC-V14-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    &manifest.objects[manifest.indices[id.name()]]
}

// req: INTRINSIC-V14-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| matches!(entry.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())))
}

// req: INTRINSIC-V14-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| entry.key == Key::Symbol(key))
}

// req: INTRINSIC-V14-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v13().and_then(v13::scalar_slot)
}

// req: INTRINSIC-V14-SHAPE-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v13::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v13::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v13::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v13::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}
