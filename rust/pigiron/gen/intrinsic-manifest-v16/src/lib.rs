#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v15 as v15;
use std::sync::OnceLock;

pub use v15::{Dispatch, Key, ScalarSlot, SymbolId, is_protected, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v16";

// req: INTRINSIC-V16-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v15::Id),
    ReflectApply,
    ReflectConstruct,
}

const REFLECT_APPLY: Id = Id(Identity::ReflectApply);
const REFLECT_CONSTRUCT: Id = Id(Identity::ReflectConstruct);

impl Id {
    // req: INTRINSIC-V16-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::ReflectApply => "Reflect.apply",
            Identity::ReflectConstruct => "Reflect.construct",
        }
    }

    // req: INTRINSIC-V16-ID-1
    pub fn from_v15(id: v15::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    // req: INTRINSIC-V16-ID-1
    pub fn as_v15(self) -> Option<v15::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::ReflectApply | Identity::ReflectConstruct => None,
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

// req: INTRINSIC-V16-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v15::objects()
            .iter()
            .copied()
            .map(Id::from_v15)
            .chain([REFLECT_APPLY, REFLECT_CONSTRUCT])
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

fn find_index(name: &str) -> Option<usize> {
    objects().binary_search_by_key(&name, |id| id.name()).ok()
}

// req: INTRINSIC-V16-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    find_index(name).map(|index| objects()[index])
}

// req: INTRINSIC-V16-SHAPE-1
fn lift_value(value: v15::Value) -> Value {
    match value {
        v15::Value::Undefined => Value::Undefined,
        v15::Value::NumberBits(bits) => Value::NumberBits(bits),
        v15::Value::String(string) => Value::String(string),
        v15::Value::Object(id) => Value::Object(Id::from_v15(id)),
        v15::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V16-SHAPE-1
fn lift_own(property: &v15::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: property.key,
        enumerable: property.enumerable,
        configurable: property.configurable,
        property: match property.property {
            v15::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v15::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v15),
                set: set.map(Id::from_v15),
            },
        },
    }
}

// req: INTRINSIC-V16-SHAPE-1
const fn frozen_data(name: &'static str, value: Value) -> OwnProperty {
    OwnProperty {
        key: Key::String(name),
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    }
}

const APPLY_PROPERTIES: &[OwnProperty] = &[
    frozen_data("length", Value::NumberBits(3.0_f64.to_bits())),
    frozen_data("name", Value::String("apply")),
];

const CONSTRUCT_PROPERTIES: &[OwnProperty] = &[
    frozen_data("length", Value::NumberBits(2.0_f64.to_bits())),
    frozen_data("name", Value::String("construct")),
];

// req: INTRINSIC-V16-SHAPE-1
fn reflect_method(own: &'static [OwnProperty]) -> Object {
    Object {
        prototype: intrinsic("Function.prototype"),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own,
    }
}

// req: INTRINSIC-V16-SHAPE-1
fn lift_object(id: v15::Id) -> Object {
    let original = v15::object(id);
    let mut own = Vec::new();
    if id.name() == "Reflect" {
        own.extend([
            frozen_data("apply", Value::Object(REFLECT_APPLY)),
            frozen_data("construct", Value::Object(REFLECT_CONSTRUCT)),
        ]);
    }
    own.extend(original.own.iter().map(lift_own));
    Object {
        prototype: original.prototype.map(Id::from_v15),
        call: original.call,
        construct: original.construct,
        extensible: original.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-V16-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    static DESCRIPTORS: OnceLock<Vec<Object>> = OnceLock::new();
    let descriptors = DESCRIPTORS.get_or_init(|| {
        objects()
            .iter()
            .map(|id| match id.0 {
                Identity::Inherited(id) => lift_object(id),
                Identity::ReflectApply => reflect_method(APPLY_PROPERTIES),
                Identity::ReflectConstruct => reflect_method(CONSTRUCT_PROPERTIES),
            })
            .collect()
    });
    &descriptors[find_index(id.name()).expect("canonical identity")]
}

// req: INTRINSIC-V16-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |own| matches!(own.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-V16-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|own| own.key == Key::Symbol(key))
}

// req: INTRINSIC-V16-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v15().and_then(v15::scalar_slot)
}

// req: INTRINSIC-V16-SHAPE-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v15::initial_globals()
            .iter()
            .map(|original| Global {
                name: original.name,
                value: match original.value {
                    v15::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v15::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v15::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: original.writable,
                enumerable: original.enumerable,
                configurable: original.configurable,
            })
            .collect()
    })
}
