#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v28 as v28;

// req: INTRINSIC-PROXY-LIFT-1
pub use v28::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v29";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Added {
    name: &'static str,
    length: u32,
}

// req: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-SHAPE-1
const PROXY: Added = Added {
    name: "Proxy",
    length: 2,
};
const REVOCABLE: Added = Added {
    name: "Proxy.revocable",
    length: 2,
};

// req: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-REFLECT-1
const REFLECT_ADDITIONS: [Added; 10] = [
    Added {
        name: "Reflect.defineProperty",
        length: 3,
    },
    Added {
        name: "Reflect.deleteProperty",
        length: 2,
    },
    Added {
        name: "Reflect.get",
        length: 2,
    },
    Added {
        name: "Reflect.getOwnPropertyDescriptor",
        length: 2,
    },
    Added {
        name: "Reflect.getPrototypeOf",
        length: 1,
    },
    Added {
        name: "Reflect.has",
        length: 2,
    },
    Added {
        name: "Reflect.isExtensible",
        length: 1,
    },
    Added {
        name: "Reflect.preventExtensions",
        length: 1,
    },
    Added {
        name: "Reflect.set",
        length: 3,
    },
    Added {
        name: "Reflect.setPrototypeOf",
        length: 2,
    },
];

impl Added {
    fn function_name(self) -> &'static str {
        self.name.split_once('.').map_or(self.name, |(_, key)| key)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v28::Id),
    Added(Added),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

impl Id {
    // req: INTRINSIC-PROXY-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Added(added) => added.name,
        }
    }

    // req: INTRINSIC-PROXY-ID-1
    pub fn from_v28(id: v28::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    // req: INTRINSIC-PROXY-ID-1
    pub fn as_v28(self) -> Option<v28::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::Added(_) => None,
        }
    }

    fn added(added: Added) -> Self {
        Self(Identity::Added(added))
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

// req: INTRINSIC-PROXY-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Box<[Id]>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v28::objects().iter().copied().map(Id::from_v28).collect();
        ids.extend(
            [PROXY, REVOCABLE]
                .into_iter()
                .chain(REFLECT_ADDITIONS)
                .map(Id::added),
        );
        ids.sort_unstable_by_key(|id| id.name());
        ids.into_boxed_slice()
    })
}

fn index(name: &str) -> Option<usize> {
    objects().binary_search_by_key(&name, |id| id.name()).ok()
}

// req: INTRINSIC-PROXY-QUERY-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).map(|position| objects()[position])
}

// req: INTRINSIC-PROXY-LIFT-1
fn lift_value(value: v28::Value) -> Value {
    match value {
        v28::Value::Undefined => Value::Undefined,
        v28::Value::NumberBits(bits) => Value::NumberBits(bits),
        v28::Value::String(string) => Value::String(string),
        v28::Value::Object(id) => Value::Object(Id::from_v28(id)),
        v28::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-PROXY-LIFT-1
fn lift_own(own: &v28::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v28::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v28::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v28),
            set: set.map(Id::from_v28),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

// req: INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-REFLECT-1
fn locked(key: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-REFLECT-1
fn reflect_own(inherited: &[v28::OwnProperty]) -> Box<[OwnProperty]> {
    let mut own = Vec::with_capacity(inherited.len() + REFLECT_ADDITIONS.len());
    let mut additions = REFLECT_ADDITIONS.into_iter().peekable();
    for row in inherited {
        while let Some(next) = additions.peek() {
            let key = next.function_name();
            if matches!(row.key, Key::String(existing) if existing < key) {
                break;
            }
            own.push(locked(key, Value::Object(Id::added(*next))));
            additions.next();
        }
        own.push(lift_own(row));
    }
    own.into_boxed_slice()
}

// req: INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-REFLECT-1
fn added_own(added: Added) -> Box<[OwnProperty]> {
    let mut own = vec![
        locked(
            "length",
            Value::NumberBits(f64::from(added.length).to_bits()),
        ),
        locked("name", Value::String(added.function_name())),
    ];
    if added == PROXY {
        own.push(locked("revocable", Value::Object(Id::added(REVOCABLE))));
    }
    own.into_boxed_slice()
}

struct Entry {
    own: OnceLock<Box<[OwnProperty]>>,
    object: OnceLock<Object>,
}

// req: INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-QUERY-1
pub fn object(id: Id) -> &'static Object {
    static ENTRIES: OnceLock<Box<[Entry]>> = OnceLock::new();
    let entries = ENTRIES.get_or_init(|| {
        objects()
            .iter()
            .map(|_| Entry {
                own: OnceLock::new(),
                object: OnceLock::new(),
            })
            .collect()
    });
    let entry = &entries[index(id.name()).expect("manifest ID must be enumerated")];
    entry.object.get_or_init(|| match id.0 {
        Identity::Inherited(previous) => {
            let inherited = v28::object(previous);
            let own = entry.own.get_or_init(|| {
                if previous.name() == "Reflect" {
                    reflect_own(inherited.own)
                } else {
                    inherited.own.iter().map(lift_own).collect()
                }
            });
            Object {
                prototype: inherited.prototype.map(Id::from_v28),
                call: inherited.call,
                construct: inherited.construct,
                extensible: inherited.extensible,
                own,
            }
        }
        Identity::Added(added) => {
            let (call, construct) = if added == PROXY {
                (Dispatch::ThrowTypeError, Dispatch::Native)
            } else {
                (Dispatch::Native, Dispatch::Absent)
            };
            let prototype = v28::intrinsic("Function.prototype")
                .expect("Function.prototype must exist in the inherited manifest");
            Object {
                prototype: Some(Id::from_v28(prototype)),
                call,
                construct,
                extensible: false,
                own: entry.own.get_or_init(|| added_own(added)),
            }
        }
    })
}

fn equals_utf16(name: &str, key: &[u16]) -> bool {
    name.encode_utf16().eq(key.iter().copied())
}

// req: INTRINSIC-PROXY-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| matches!(row.key, Key::String(name) if equals_utf16(name, key)))
}

// req: INTRINSIC-PROXY-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v28().and_then(v28::scalar_slot)
}

// req: INTRINSIC-PROXY-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Box<[Global]>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        let inherited = v28::initial_globals();
        let mut globals = Vec::with_capacity(inherited.len() + 1);
        for global in inherited {
            let value = match global.value {
                v28::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                v28::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                v28::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
            };
            globals.push(Global {
                name: global.name,
                value,
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            });
            if global.name == "Promise" {
                globals.push(Global {
                    name: "Proxy",
                    value: GlobalValue::Static(Value::Object(Id::added(PROXY))),
                    writable: false,
                    enumerable: false,
                    configurable: false,
                });
            }
        }
        globals.into_boxed_slice()
    })
}

// req: INTRINSIC-PROXY-GLOBALS-1, INTRINSIC-PROXY-QUERY-1
pub fn is_protected(name: &[u16]) -> bool {
    equals_utf16("Proxy", name) || v28::is_protected(name)
}
