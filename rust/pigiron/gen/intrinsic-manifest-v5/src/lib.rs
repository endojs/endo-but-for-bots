#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v4 as v4;
pub use v4::{Dispatch, Key, SymbolId};

// req-none: INTRINSIC-V5-HOST-1 — The library uses deterministic in-memory tables with no entropy consumer; verify the linked imports.

pub const PROFILE: &str = "locked-realm-bootstrap-v5";

const CATCH_NAME: &str = "Promise.prototype.catch";
const FINALLY_NAME: &str = "Promise.prototype.finally";

// req: INTRINSIC-V5-ID-1, INTRINSIC-V5-CLOSED-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v4::Id),
    Catch,
    Finally,
}

const CATCH: Id = Id(Identity::Catch);
const FINALLY: Id = Id(Identity::Finally);

// req: INTRINSIC-V5-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Catch => CATCH_NAME,
            Identity::Finally => FINALLY_NAME,
        }
    }

    pub fn from_v4(id: v4::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    pub fn as_v4(self) -> Option<v4::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::Catch | Identity::Finally => None,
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

// req: INTRINSIC-V5-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Box<[Id]>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v4::objects().iter().copied().map(Id::from_v4).collect();
        ids.extend([CATCH, FINALLY]);
        ids.sort_unstable_by_key(|id| id.name());
        ids.into_boxed_slice()
    })
}

// req: INTRINSIC-V5-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    match name {
        CATCH_NAME => Some(CATCH),
        FINALLY_NAME => Some(FINALLY),
        _ => v4::intrinsic(name).map(Id::from_v4),
    }
}

// req: INTRINSIC-V5-CLOSED-1
fn lift_value(value: v4::Value) -> Value {
    match value {
        v4::Value::Undefined => Value::Undefined,
        v4::Value::NumberBits(bits) => Value::NumberBits(bits),
        v4::Value::String(string) => Value::String(string),
        v4::Value::Object(id) => Value::Object(Id::from_v4(id)),
        v4::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V5-CLOSED-1
fn lift_own(own: &v4::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v4::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v4::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v4),
            set: set.map(Id::from_v4),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

// req: INTRINSIC-V5-SHAPE-1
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

// req: INTRINSIC-V5-SHAPE-1, INTRINSIC-V5-CLOSED-1
fn lift_object(id: v4::Id) -> Object {
    let predecessor = v4::object(id);
    let mut own: Vec<_> = predecessor.own.iter().map(lift_own).collect();
    // req: INTRINSIC-V5-SHAPE-1, INTRINSIC-V5-GLOBALS-1
    if id.name() == "Promise.prototype" {
        // The inherited order is constructor, then, Symbol.toStringTag.
        own.insert(0, frozen_data("catch", Value::Object(CATCH)));
        own.insert(2, frozen_data("finally", Value::Object(FINALLY)));
    }
    Object {
        prototype: predecessor.prototype.map(Id::from_v4),
        call: predecessor.call,
        construct: predecessor.construct,
        extensible: predecessor.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-V5-SHAPE-1
fn promise_method(own: &'static [OwnProperty]) -> Object {
    Object {
        prototype: intrinsic("Function.prototype"),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own,
    }
}

// req: INTRINSIC-V5-SHAPE-1, INTRINSIC-V5-CLOSED-1
pub fn object(id: Id) -> &'static Object {
    const LENGTH: OwnProperty = frozen_data("length", Value::NumberBits(1.0_f64.to_bits()));
    const CATCH_OWN: &[OwnProperty] = &[LENGTH, frozen_data("name", Value::String("catch"))];
    const FINALLY_OWN: &[OwnProperty] = &[LENGTH, frozen_data("name", Value::String("finally"))];
    static OBJECTS: OnceLock<Box<[Object]>> = OnceLock::new();
    let rows = OBJECTS.get_or_init(|| {
        objects()
            .iter()
            .map(|id| match id.0 {
                Identity::Inherited(id) => lift_object(id),
                Identity::Catch => promise_method(CATCH_OWN),
                Identity::Finally => promise_method(FINALLY_OWN),
            })
            .collect()
    });
    let index = objects()
        .binary_search_by_key(&id.name(), |candidate| candidate.name())
        .expect("canonical intrinsic identity");
    &rows[index]
}

// req: INTRINSIC-V5-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-V5-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-V5-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    v4::symbols()
}

// req: INTRINSIC-V5-GLOBALS-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    v4::symbol(name)
}

// req: INTRINSIC-V5-GLOBALS-1, INTRINSIC-V5-CLOSED-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Box<[Global]>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v4::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v4::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v4::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v4::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}

// req: INTRINSIC-V5-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v4::is_protected(name)
}
