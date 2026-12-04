#![forbid(unsafe_code)]

use std::sync::LazyLock;

use pigiron_intrinsic_manifest_v30 as v30;

// req: INTRINSIC-ARRSEARCH-QUERY-1
pub use v30::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-ARRSEARCH-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v31";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

// req: INTRINSIC-ARRSEARCH-LIFT-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v30::Id),
    Search {
        name: &'static str,
        key: &'static str,
    },
}

// req: INTRINSIC-ARRSEARCH-ID-1, INTRINSIC-ARRSEARCH-ARRAY-1
const SEARCH_METHODS: [(&str, Id); 3] = [
    (
        "forEach",
        Id(Identity::Search {
            name: "Array.prototype.includes",
            key: "includes",
        }),
    ),
    (
        "forEach",
        Id(Identity::Search {
            name: "Array.prototype.indexOf",
            key: "indexOf",
        }),
    ),
    (
        "keys",
        Id(Identity::Search {
            name: "Array.prototype.lastIndexOf",
            key: "lastIndexOf",
        }),
    ),
];

impl Id {
    // req: INTRINSIC-ARRSEARCH-ID-1, INTRINSIC-ARRSEARCH-LIFT-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Search { name, .. } => name,
        }
    }

    // req: INTRINSIC-ARRSEARCH-LIFT-1
    pub fn from_v30(id: v30::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    // req: INTRINSIC-ARRSEARCH-LIFT-1
    pub fn as_v30(self) -> Option<v30::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::Search { .. } => None,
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

// req: INTRINSIC-ARRSEARCH-ID-1
static IDS: LazyLock<Vec<Id>> = LazyLock::new(|| {
    let mut ids: Vec<_> = v30::objects().iter().copied().map(Id::from_v30).collect();
    ids.extend(SEARCH_METHODS.map(|(_, id)| id));
    ids.sort_unstable_by_key(|id| id.name());
    ids
});

// req: INTRINSIC-ARRSEARCH-ID-1
pub fn objects() -> &'static [Id] {
    &IDS
}

fn index(name: &str) -> Option<usize> {
    IDS.binary_search_by(|id| id.name().cmp(name)).ok()
}

// req: INTRINSIC-ARRSEARCH-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).map(|index| IDS[index])
}

// req: INTRINSIC-ARRSEARCH-GRAPH-1, INTRINSIC-ARRSEARCH-GLOBALS-1
fn lift_value(value: v30::Value) -> Value {
    match value {
        v30::Value::Undefined => Value::Undefined,
        v30::Value::NumberBits(bits) => Value::NumberBits(bits),
        v30::Value::String(string) => Value::String(string),
        v30::Value::Object(id) => Value::Object(Id::from_v30(id)),
        v30::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-ARRSEARCH-GRAPH-1
fn lift_row(row: &v30::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property: match row.property {
            v30::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v30::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v30),
                set: set.map(Id::from_v30),
            },
        },
    }
}

fn frozen_row(key: &'static str, value: Value) -> OwnProperty {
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

fn inherited_rows(id: v30::Id) -> Vec<OwnProperty> {
    let mut rows = Vec::new();
    for row in v30::object(id).own {
        rows.push(lift_row(row));
        // req: INTRINSIC-ARRSEARCH-ARRAY-1
        if id.name() == "Array.prototype" {
            for (after, method) in SEARCH_METHODS {
                if let Identity::Search { key, .. } = method.0
                    && row.key == Key::String(after)
                {
                    rows.push(frozen_row(key, Value::Object(method)));
                }
            }
        }
    }
    rows
}

static OWN_ROWS: LazyLock<Vec<Vec<OwnProperty>>> = LazyLock::new(|| {
    IDS.iter()
        .map(|id| match id.0 {
            Identity::Inherited(previous) => inherited_rows(previous),
            // req: INTRINSIC-ARRSEARCH-METHOD-1
            Identity::Search { key, .. } => vec![
                frozen_row("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
                frozen_row("name", Value::String(key)),
            ],
        })
        .collect()
});

static OBJECTS: LazyLock<Vec<Object>> = LazyLock::new(|| {
    let function_prototype = intrinsic("Function.prototype").expect("inherited Function.prototype");
    IDS.iter()
        .zip(OWN_ROWS.iter())
        .map(|(id, own)| match id.0 {
            // req: INTRINSIC-ARRSEARCH-GRAPH-1
            Identity::Inherited(previous) => {
                let object = v30::object(previous);
                Object {
                    prototype: object.prototype.map(Id::from_v30),
                    call: object.call,
                    construct: object.construct,
                    extensible: object.extensible,
                    own,
                }
            }
            // req: INTRINSIC-ARRSEARCH-METHOD-1
            Identity::Search { .. } => Object {
                prototype: Some(function_prototype),
                call: Dispatch::Native,
                construct: Dispatch::Absent,
                extensible: false,
                own,
            },
        })
        .collect()
});

pub fn object(id: Id) -> &'static Object {
    &OBJECTS[index(id.name()).expect("manifest ID")]
}

// req: INTRINSIC-ARRSEARCH-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-ARRSEARCH-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-ARRSEARCH-GRAPH-1, INTRINSIC-ARRSEARCH-METHOD-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v30().and_then(v30::scalar_slot)
}

// req: INTRINSIC-ARRSEARCH-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: LazyLock<Vec<Global>> = LazyLock::new(|| {
        v30::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v30::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v30::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v30::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    });
    &GLOBALS
}

// req: INTRINSIC-ARRSEARCH-PROTECT-1
pub fn is_protected(name: &[u16]) -> bool {
    v30::is_protected(name)
}
