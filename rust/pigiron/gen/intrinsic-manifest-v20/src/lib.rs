#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v19 as v19;

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
pub use v19::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
pub const PROFILE: &str = "locked-realm-bootstrap-v20";

const CHAR_CODE_AT: &str = "String.prototype.charCodeAt";

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Retained(v19::Id),
    CharCodeAt,
}

impl Id {
    // req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Retained(id) => id.name(),
            Identity::CharCodeAt => CHAR_CODE_AT,
        }
    }

    // req: INTRINSIC-STRCCA-API-1
    pub fn from_v19(id: v19::Id) -> Self {
        Self(Identity::Retained(id))
    }

    // req: INTRINSIC-STRCCA-API-1
    pub fn as_v19(self) -> Option<v19::Id> {
        match self.0 {
            Identity::Retained(id) => Some(id),
            Identity::CharCodeAt => None,
        }
    }
}

// req: INTRINSIC-STRCCA-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

// req: INTRINSIC-STRCCA-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

// req: INTRINSIC-STRCCA-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

// req: INTRINSIC-STRCCA-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

// req: INTRINSIC-STRCCA-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

// req: INTRINSIC-STRCCA-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

struct Graph {
    ids: Vec<Id>,
    rows: Vec<Object>,
    globals: Vec<Global>,
}

// req: INTRINSIC-STRCCA-ID-1
fn graph() -> &'static Graph {
    static COMPLETE: OnceLock<Graph> = OnceLock::new();
    COMPLETE.get_or_init(|| {
        let mut ids: Vec<_> = v19::objects().iter().copied().map(Id::from_v19).collect();
        ids.push(Id(Identity::CharCodeAt));
        ids.sort_unstable_by_key(|id| id.name().as_bytes());

        let rows = ids
            .iter()
            .map(|&id| match id.0 {
                Identity::Retained(prior) => lift_object(prior, Id(Identity::CharCodeAt)),
                Identity::CharCodeAt => char_code_at_object(),
            })
            .collect();
        let globals = v19::initial_globals().iter().map(lift_global).collect();

        Graph { ids, rows, globals }
    })
}

// req: INTRINSIC-STRCCA-ID-1
fn lift_value(value: v19::Value) -> Value {
    match value {
        v19::Value::Undefined => Value::Undefined,
        v19::Value::NumberBits(bits) => Value::NumberBits(bits),
        v19::Value::String(string) => Value::String(string),
        v19::Value::Object(id) => Value::Object(Id::from_v19(id)),
        v19::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-STRCCA-ID-1
fn lift_own(row: &v19::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property: match row.property {
            v19::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v19::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v19),
                set: set.map(Id::from_v19),
            },
        },
    }
}

// req: INTRINSIC-STRCCA-ID-1
fn lift_global(row: &v19::Global) -> Global {
    Global {
        name: row.name,
        value: match row.value {
            v19::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v19::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v19::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: row.writable,
        enumerable: row.enumerable,
        configurable: row.configurable,
    }
}

// req: INTRINSIC-STRCCA-SHAPE-1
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

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-SHAPE-1
fn lift_object(id: v19::Id, method: Id) -> Object {
    let prior = v19::object(id);
    let mut own: Vec<_> = prior.own.iter().map(lift_own).collect();
    if id.name() == "String.prototype" {
        own.insert(2, locked_data("charCodeAt", Value::Object(method)));
    }
    Object {
        prototype: prior.prototype.map(Id::from_v19),
        call: prior.call,
        construct: prior.construct,
        extensible: prior.extensible,
        // The public API gives each ordered descriptor slice a static lifetime.
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-STRCCA-SHAPE-1
fn char_code_at_object() -> Object {
    const OWN: &[OwnProperty] = &[
        locked_data("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
        locked_data("name", Value::String("charCodeAt")),
    ];
    let prototype = v19::intrinsic("Function.prototype").expect("v19 reserves Function.prototype");
    Object {
        prototype: Some(Id::from_v19(prototype)),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: OWN,
    }
}

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
pub fn objects() -> &'static [Id] {
    &graph().ids
}

// req: INTRINSIC-STRCCA-API-1
fn lookup(name: &str) -> Result<usize, usize> {
    objects().binary_search_by(|id| id.name().as_bytes().cmp(name.as_bytes()))
}

// req: INTRINSIC-STRCCA-API-1
pub fn intrinsic(name: &str) -> Option<Id> {
    lookup(name).ok().map(|index| objects()[index])
}

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
pub fn object(id: Id) -> &'static Object {
    let index = lookup(id.name()).expect("every Id belongs to the catalogue");
    &graph().rows[index]
}

// req: INTRINSIC-STRCCA-API-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|row| match row.key {
        Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-STRCCA-API-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-SHAPE-1, INTRINSIC-STRCCA-API-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v19().and_then(v19::scalar_slot)
}

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
pub fn initial_globals() -> &'static [Global] {
    &graph().globals
}

// req: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
pub fn is_protected(name: &[u16]) -> bool {
    v19::is_protected(name)
}
