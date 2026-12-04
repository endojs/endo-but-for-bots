#![forbid(unsafe_code)]

use std::sync::LazyLock;

use pigiron_intrinsic_manifest_v33 as v33;

// req: INTRINSIC-FINALIZATION-LIFT-1
pub use v33::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-FINALIZATION-IDS-1
pub const PROFILE: &str = "locked-realm-bootstrap-v34";

// req: INTRINSIC-FINALIZATION-IDS-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v33::Id),
    Constructor,
    Prototype,
    Register,
    Unregister,
}

const CONSTRUCTOR: Id = Id(Identity::Constructor);
const PROTOTYPE: Id = Id(Identity::Prototype);
const REGISTER: Id = Id(Identity::Register);
const UNREGISTER: Id = Id(Identity::Unregister);
const NAME: &str = "FinalizationRegistry";

impl Id {
    // req: INTRINSIC-FINALIZATION-IDS-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Constructor => NAME,
            Identity::Prototype => "FinalizationRegistry.prototype",
            Identity::Register => "FinalizationRegistry.prototype.register",
            Identity::Unregister => "FinalizationRegistry.prototype.unregister",
        }
    }

    // req: INTRINSIC-FINALIZATION-IDS-1
    pub fn from_v33(id: v33::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    // req: INTRINSIC-FINALIZATION-IDS-1
    pub fn as_v33(self) -> Option<v33::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            _ => None,
        }
    }
}

// req: INTRINSIC-FINALIZATION-EQUALITY-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

// req: INTRINSIC-FINALIZATION-EQUALITY-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

// req: INTRINSIC-FINALIZATION-EQUALITY-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

// req: INTRINSIC-FINALIZATION-EQUALITY-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

// req: INTRINSIC-FINALIZATION-EQUALITY-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

// req: INTRINSIC-FINALIZATION-EQUALITY-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

// req: INTRINSIC-FINALIZATION-IDS-1
static IDS: LazyLock<Vec<Id>> = LazyLock::new(|| {
    let mut ids: Vec<_> = v33::objects().iter().copied().map(Id::from_v33).collect();
    ids.extend([CONSTRUCTOR, PROTOTYPE, REGISTER, UNREGISTER]);
    ids.sort_unstable_by_key(|id| id.name());
    ids
});

// req: INTRINSIC-FINALIZATION-IDS-1
pub fn objects() -> &'static [Id] {
    &IDS
}

// req: INTRINSIC-FINALIZATION-IDS-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let ids = objects();
    ids.binary_search_by(|id| id.name().cmp(name))
        .ok()
        .map(|index| ids[index])
}

// req: INTRINSIC-FINALIZATION-LIFT-1
fn lift_value(value: v33::Value) -> Value {
    match value {
        v33::Value::Undefined => Value::Undefined,
        v33::Value::NumberBits(bits) => Value::NumberBits(bits),
        v33::Value::String(string) => Value::String(string),
        v33::Value::Object(id) => Value::Object(Id::from_v33(id)),
        v33::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-FINALIZATION-LIFT-1
fn lift_object(id: v33::Id) -> Object {
    let base = v33::object(id);
    let own = base
        .own
        .iter()
        .map(|row| OwnProperty {
            key: row.key,
            enumerable: row.enumerable,
            configurable: row.configurable,
            property: match row.property {
                v33::Property::Data { value, writable } => Property::Data {
                    value: lift_value(value),
                    writable,
                },
                v33::Property::Accessor { get, set } => Property::Accessor {
                    get: get.map(Id::from_v33),
                    set: set.map(Id::from_v33),
                },
            },
        })
        .collect::<Box<[_]>>();
    Object {
        prototype: base.prototype.map(Id::from_v33),
        call: base.call,
        construct: base.construct,
        extensible: base.extensible,
        own: Box::leak(own),
    }
}

// req: INTRINSIC-FINALIZATION-SHAPE-1
const fn data(key: Key, value: Value) -> OwnProperty {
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

// req: INTRINSIC-FINALIZATION-SHAPE-1
fn added_object(identity: Identity) -> Object {
    let (prototype_name, call, construct, own): (_, _, _, &'static [OwnProperty]) = match identity {
        Identity::Constructor => (
            "Function.prototype",
            Dispatch::Native,
            Dispatch::Native,
            const {
                &[
                    data(Key::String("length"), Value::NumberBits(1.0_f64.to_bits())),
                    data(Key::String("name"), Value::String(NAME)),
                    data(Key::String("prototype"), Value::Object(PROTOTYPE)),
                ]
            },
        ),
        Identity::Prototype => (
            "Object.prototype",
            Dispatch::Absent,
            Dispatch::Absent,
            Box::leak(Box::new([
                data(Key::String("constructor"), Value::Object(CONSTRUCTOR)),
                data(Key::String("register"), Value::Object(REGISTER)),
                data(Key::String("unregister"), Value::Object(UNREGISTER)),
                data(
                    Key::Symbol(symbol("toStringTag").expect("inherited toStringTag")),
                    Value::String(NAME),
                ),
            ])),
        ),
        Identity::Register => (
            "Function.prototype",
            Dispatch::Native,
            Dispatch::Absent,
            const {
                &[
                    data(Key::String("length"), Value::NumberBits(2.0_f64.to_bits())),
                    data(Key::String("name"), Value::String("register")),
                ]
            },
        ),
        Identity::Unregister => (
            "Function.prototype",
            Dispatch::Native,
            Dispatch::Absent,
            const {
                &[
                    data(Key::String("length"), Value::NumberBits(1.0_f64.to_bits())),
                    data(Key::String("name"), Value::String("unregister")),
                ]
            },
        ),
        Identity::Inherited(_) => unreachable!("inherited metadata is lifted"),
    };
    Object {
        prototype: Some(Id::from_v33(
            v33::intrinsic(prototype_name).expect("inherited prototype"),
        )),
        call,
        construct,
        extensible: false,
        own,
    }
}

static OBJECTS: LazyLock<Vec<Object>> = LazyLock::new(|| {
    objects()
        .iter()
        .map(|id| match id.0 {
            Identity::Inherited(base) => lift_object(base),
            added => added_object(added),
        })
        .collect()
});

// req: INTRINSIC-FINALIZATION-LIFT-1, INTRINSIC-FINALIZATION-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    let index = objects()
        .binary_search_by_key(&id.name(), |candidate| candidate.name())
        .expect("every Id belongs to the manifest");
    &OBJECTS[index]
}

// req: INTRINSIC-FINALIZATION-LIFT-1, INTRINSIC-FINALIZATION-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-FINALIZATION-LIFT-1, INTRINSIC-FINALIZATION-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-FINALIZATION-LIFT-1, INTRINSIC-FINALIZATION-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v33().and_then(v33::scalar_slot)
}

static GLOBALS: LazyLock<Vec<Global>> = LazyLock::new(|| {
    // req: INTRINSIC-FINALIZATION-LIFT-1
    let mut globals: Vec<_> = v33::initial_globals()
        .iter()
        .map(|recipe| Global {
            name: recipe.name,
            value: match recipe.value {
                v33::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                v33::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                v33::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
            },
            writable: recipe.writable,
            enumerable: recipe.enumerable,
            configurable: recipe.configurable,
        })
        .collect();
    // req: INTRINSIC-FINALIZATION-GLOBALS-1
    globals.push(Global {
        name: NAME,
        value: GlobalValue::Static(Value::Object(CONSTRUCTOR)),
        writable: false,
        enumerable: false,
        configurable: false,
    });
    globals
});

// req: INTRINSIC-FINALIZATION-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    &GLOBALS
}

// req: INTRINSIC-FINALIZATION-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    NAME.encode_utf16().eq(name.iter().copied()) || v33::is_protected(name)
}
