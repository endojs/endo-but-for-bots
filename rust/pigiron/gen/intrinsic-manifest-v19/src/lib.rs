#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v18 as v18;

// req: INTRINSIC-STRING-SHAPE-1
pub use v18::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-STRING-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v19";

// req: INTRINSIC-STRING-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Previous(v18::Id),
    FromCharCode,
    Slice,
}

const FROM_CHAR_CODE: Id = Id(Identity::FromCharCode);
const SLICE: Id = Id(Identity::Slice);

// req: INTRINSIC-STRING-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Previous(id) => id.name(),
            Identity::FromCharCode => "String.fromCharCode",
            Identity::Slice => "String.prototype.slice",
        }
    }

    pub fn from_v18(id: v18::Id) -> Self {
        Self(Identity::Previous(id))
    }

    pub fn as_v18(self) -> Option<v18::Id> {
        match self.0 {
            Identity::Previous(id) => Some(id),
            Identity::FromCharCode | Identity::Slice => None,
        }
    }
}

// req: INTRINSIC-STRING-SHAPE-1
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

// req: INTRINSIC-STRING-SHAPE-1
fn lift_value(value: v18::Value) -> Value {
    match value {
        v18::Value::Undefined => Value::Undefined,
        v18::Value::NumberBits(bits) => Value::NumberBits(bits),
        v18::Value::String(text) => Value::String(text),
        v18::Value::Object(id) => Value::Object(Id::from_v18(id)),
        v18::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-STRING-SHAPE-1
fn lift_property(row: &v18::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v18::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v18::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v18),
            set: set.map(Id::from_v18),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

// req: INTRINSIC-STRING-SHAPE-1
fn lift_global(row: &v18::Global) -> Global {
    let value = match row.value {
        v18::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v18::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v18::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: row.name,
        value,
        writable: row.writable,
        enumerable: row.enumerable,
        configurable: row.configurable,
    }
}

// req: INTRINSIC-STRING-SHAPE-1
fn locked_data(key: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-STRING-SHAPE-1
fn own_rows(id: Id) -> Box<[OwnProperty]> {
    let rows = match id.0 {
        Identity::Previous(previous) => {
            let mut rows: Vec<_> = v18::object(previous)
                .own
                .iter()
                .map(lift_property)
                .collect();
            match previous.name() {
                "String" => rows.push(locked_data("fromCharCode", Value::Object(FROM_CHAR_CODE))),
                "String.prototype" => rows.insert(2, locked_data("slice", Value::Object(SLICE))),
                _ => {}
            }
            rows
        }
        Identity::FromCharCode => vec![
            locked_data("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
            locked_data("name", Value::String("fromCharCode")),
        ],
        Identity::Slice => vec![
            locked_data("length", Value::NumberBits(0x4000_0000_0000_0000)),
            locked_data("name", Value::String("slice")),
        ],
    };
    rows.into_boxed_slice()
}

// req: INTRINSIC-STRING-SHAPE-1
fn shape(id: Id, own: &'static [OwnProperty], function_prototype: Id) -> Object {
    if let Some(previous) = id.as_v18() {
        let row = v18::object(previous);
        return Object {
            prototype: row.prototype.map(Id::from_v18),
            call: row.call,
            construct: row.construct,
            extensible: row.extensible,
            own,
        };
    }
    Object {
        prototype: Some(function_prototype),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own,
    }
}

struct Graph {
    ids: Box<[Id]>,
    shapes: Box<[Object]>,
    globals: Box<[Global]>,
}

// req: INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1
fn graph() -> &'static Graph {
    static GRAPH: OnceLock<Graph> = OnceLock::new();
    // Private static storage lends the published shapes their immutable own slices.
    static OWN_ROWS: OnceLock<Box<[Box<[OwnProperty]>]>> = OnceLock::new();
    GRAPH.get_or_init(|| {
        let mut ids: Vec<_> = v18::objects().iter().copied().map(Id::from_v18).collect();
        ids.extend([FROM_CHAR_CODE, SLICE]);
        ids.sort_unstable_by_key(|id| id.name().as_bytes());

        let function_prototype = ids[ids
            .binary_search_by_key(&"Function.prototype", |id| id.name())
            .expect("Function.prototype is a predecessor identity")];
        let rows = OWN_ROWS.get_or_init(|| ids.iter().copied().map(own_rows).collect());
        let shapes = ids
            .iter()
            .copied()
            .zip(rows.iter())
            .map(|(id, own)| shape(id, own, function_prototype))
            .collect();
        let globals = v18::initial_globals().iter().map(lift_global).collect();
        Graph {
            ids: ids.into_boxed_slice(),
            shapes,
            globals,
        }
    })
}

// req: INTRINSIC-STRING-ID-1
pub fn objects() -> &'static [Id] {
    &graph().ids
}

// req: INTRINSIC-STRING-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let ids = objects();
    ids.binary_search_by_key(&name.as_bytes(), |id| id.name().as_bytes())
        .ok()
        .map(|index| ids[index])
}

// req: INTRINSIC-STRING-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    let graph = graph();
    let index = graph
        .ids
        .binary_search_by_key(&id.name().as_bytes(), |id| id.name().as_bytes())
        .expect("every v19 identity has a shape");
    &graph.shapes[index]
}

// req: INTRINSIC-STRING-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |row| matches!(row.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-STRING-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-STRING-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v18().and_then(v18::scalar_slot)
}

// req: INTRINSIC-STRING-SHAPE-1
pub fn initial_globals() -> &'static [Global] {
    &graph().globals
}

// req: INTRINSIC-STRING-SHAPE-1
pub fn is_protected(name: &[u16]) -> bool {
    v18::is_protected(name)
}
