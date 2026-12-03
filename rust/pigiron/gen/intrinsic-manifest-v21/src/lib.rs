#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v20 as v20;
use std::sync::OnceLock;

// req: INTRINSIC-ARRCB-API-1
pub use v20::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-ARRCB-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v21";

// req: INTRINSIC-ARRCB-API-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Retained(v20::Id),
    Added(Addition),
}

// req: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-SHAPE-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Addition {
    Species,
    Every,
    Filter,
    Some,
}

impl Addition {
    const ALL: [Self; 4] = [Self::Species, Self::Every, Self::Filter, Self::Some];

    fn id(self) -> Id {
        Id(Identity::Added(self))
    }

    // req: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-SHAPE-1
    fn metadata(self) -> (&'static str, &'static str, u64) {
        const ONE: u64 = 0x3ff0_0000_0000_0000;
        match self {
            Self::Species => ("Array.get [@@species]", "get [Symbol.species]", 0),
            Self::Every => ("Array.prototype.every", "every", ONE),
            Self::Filter => ("Array.prototype.filter", "filter", ONE),
            Self::Some => ("Array.prototype.some", "some", ONE),
        }
    }

    // req: INTRINSIC-ARRCB-SHAPE-1
    fn object(self, function_prototype: Id) -> Object {
        let (_, name, length) = self.metadata();
        Object {
            prototype: Some(function_prototype),
            call: Dispatch::Native,
            construct: Dispatch::Absent,
            extensible: false,
            own: Box::leak(Box::new([
                frozen_data("length", Value::NumberBits(length)),
                frozen_data("name", Value::String(name)),
            ])),
        }
    }
}

impl Id {
    // req: INTRINSIC-ARRCB-API-1
    pub fn from_v20(id: v20::Id) -> Self {
        Self(Identity::Retained(id))
    }

    // req: INTRINSIC-ARRCB-API-1
    pub fn as_v20(self) -> Option<v20::Id> {
        match self.0 {
            Identity::Retained(id) => Some(id),
            Identity::Added(_) => None,
        }
    }

    // req: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Retained(id) => id.name(),
            Identity::Added(addition) => addition.metadata().0,
        }
    }
}

// req: INTRINSIC-ARRCB-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

// req: INTRINSIC-ARRCB-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

// req: INTRINSIC-ARRCB-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

// req: INTRINSIC-ARRCB-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

// req: INTRINSIC-ARRCB-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

// req: INTRINSIC-ARRCB-API-1
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

struct Graph {
    ids: Box<[Id]>,
    rows: Box<[Object]>,
    globals: Box<[Global]>,
}

fn locate(ids: &[Id], name: &str) -> Option<usize> {
    ids.binary_search_by(|id| id.name().as_bytes().cmp(name.as_bytes()))
        .ok()
}

fn graph() -> &'static Graph {
    static GRAPH: OnceLock<Graph> = OnceLock::new();

    // req: INTRINSIC-ARRCB-ID-1
    GRAPH.get_or_init(|| {
        let mut ids: Vec<_> = v20::objects()
            .iter()
            .copied()
            .map(Id::from_v20)
            .chain(Addition::ALL.map(Addition::id))
            .collect();
        ids.sort_unstable_by_key(|id| id.name().as_bytes());
        let function_prototype =
            ids[locate(&ids, "Function.prototype").expect("Function.prototype")];
        let rows = ids
            .iter()
            .map(|id| match id.0 {
                Identity::Retained(previous) => lift_object(previous),
                Identity::Added(addition) => addition.object(function_prototype),
            })
            .collect();
        let globals = v20::initial_globals().iter().map(lift_global).collect();
        Graph {
            ids: ids.into_boxed_slice(),
            rows,
            globals,
        }
    })
}

// req: INTRINSIC-ARRCB-ID-1
fn lift_value(value: v20::Value) -> Value {
    match value {
        v20::Value::Undefined => Value::Undefined,
        v20::Value::NumberBits(bits) => Value::NumberBits(bits),
        v20::Value::String(string) => Value::String(string),
        v20::Value::Object(id) => Value::Object(Id::from_v20(id)),
        v20::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-ARRCB-ID-1
fn lift_property(source: &v20::OwnProperty) -> OwnProperty {
    let property = match source.property {
        v20::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v20::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v20),
            set: set.map(Id::from_v20),
        },
    };
    OwnProperty {
        key: source.key,
        enumerable: source.enumerable,
        configurable: source.configurable,
        property,
    }
}

// req: INTRINSIC-ARRCB-ID-1
fn lift_object(id: v20::Id) -> Object {
    let source = v20::object(id);
    let mut own: Vec<_> = source.own.iter().map(lift_property).collect();

    // req: INTRINSIC-ARRCB-SHAPE-1
    match id.name() {
        "Array" => own.push(OwnProperty {
            key: Key::Symbol(symbol("species").expect("registered species symbol")),
            enumerable: false,
            configurable: false,
            property: Property::Accessor {
                get: Some(Addition::Species.id()),
                set: None,
            },
        }),
        "Array.prototype" => {
            insert_methods(&mut own, "forEach", &[Addition::Every, Addition::Filter]);
            insert_methods(&mut own, "values", &[Addition::Some]);
        }
        _ => {}
    }

    Object {
        prototype: source.prototype.map(Id::from_v20),
        call: source.call,
        construct: source.construct,
        extensible: source.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

// req: INTRINSIC-ARRCB-SHAPE-1
fn insert_methods(own: &mut Vec<OwnProperty>, before: &'static str, methods: &[Addition]) {
    let index = own
        .iter()
        .position(|descriptor| descriptor.key == Key::String(before))
        .expect("retained Array.prototype key");
    own.splice(
        index..index,
        methods.iter().map(|&method| {
            let (_, key, _) = method.metadata();
            frozen_data(key, Value::Object(method.id()))
        }),
    );
}

// req: INTRINSIC-ARRCB-SHAPE-1
fn frozen_data(key: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-ARRCB-ID-1
fn lift_global(source: &v20::Global) -> Global {
    let value = match source.value {
        v20::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v20::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v20::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: source.name,
        value,
        writable: source.writable,
        enumerable: source.enumerable,
        configurable: source.configurable,
    }
}

// req: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
pub fn objects() -> &'static [Id] {
    &graph().ids
}

// req: INTRINSIC-ARRCB-API-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let ids = objects();
    locate(ids, name).map(|index| ids[index])
}

// req: INTRINSIC-ARRCB-API-1
pub fn object(id: Id) -> &'static Object {
    let graph = graph();
    &graph.rows[locate(&graph.ids, id.name()).expect("manifest identity")]
}

// req: INTRINSIC-ARRCB-API-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| match descriptor.key {
            Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
            Key::Symbol(_) => false,
        })
}

// req: INTRINSIC-ARRCB-API-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| descriptor.key == Key::Symbol(key))
}

// req: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-SHAPE-1, INTRINSIC-ARRCB-API-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v20().and_then(v20::scalar_slot)
}

// req: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
pub fn initial_globals() -> &'static [Global] {
    &graph().globals
}

// req: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
pub fn is_protected(name: &[u16]) -> bool {
    v20::is_protected(name)
}
