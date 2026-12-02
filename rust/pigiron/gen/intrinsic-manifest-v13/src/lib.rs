#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v12 as previous;
pub use pigiron_intrinsic_manifest_v12::{Dispatch, Key, ScalarSlot, SymbolId};

pub const PROFILE: &str = "locked-realm-bootstrap-v13";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Previous(previous::Id),
    Added(Added),
}

// req: INTRINSIC-V13-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Added {
    GeneratorPrototype,
    Next,
    Return,
    Throw,
    GeneratorFunctionPrototype,
    InertGeneratorFunction,
}

impl Added {
    const ALL: [Self; 6] = [
        Self::GeneratorPrototype,
        Self::Next,
        Self::Return,
        Self::Throw,
        Self::GeneratorFunctionPrototype,
        Self::InertGeneratorFunction,
    ];

    // req: INTRINSIC-V13-ID-1
    fn name(self) -> &'static str {
        match self {
            Self::GeneratorPrototype => "Generator.prototype",
            Self::Next => "Generator.prototype.next",
            Self::Return => "Generator.prototype.return",
            Self::Throw => "Generator.prototype.throw",
            Self::GeneratorFunctionPrototype => "GeneratorFunction.prototype",
            Self::InertGeneratorFunction => "InertGeneratorFunction",
        }
    }

    fn id(self) -> Id {
        Id(Identity::Added(self))
    }
}

impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Previous(id) => id.name(),
            Identity::Added(added) => added.name(),
        }
    }

    // req: INTRINSIC-V13-ID-1
    pub fn from_v12(id: previous::Id) -> Self {
        Self(Identity::Previous(id))
    }

    // req: INTRINSIC-V13-ID-1
    pub fn as_v12(self) -> Option<previous::Id> {
        match self.0 {
            Identity::Previous(id) => Some(id),
            Identity::Added(_) => None,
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

fn lift_value(value: previous::Value) -> Value {
    match value {
        previous::Value::Undefined => Value::Undefined,
        previous::Value::NumberBits(bits) => Value::NumberBits(bits),
        previous::Value::String(string) => Value::String(string),
        previous::Value::Object(id) => Value::Object(Id::from_v12(id)),
        previous::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

// req: INTRINSIC-V13-SHAPE-1
fn lift_object(id: previous::Id) -> Object {
    let inherited = previous::object(id);
    let own: Vec<_> = inherited
        .own
        .iter()
        .map(|entry| OwnProperty {
            key: entry.key,
            enumerable: entry.enumerable,
            configurable: entry.configurable,
            property: match entry.property {
                previous::Property::Data { value, writable } => Property::Data {
                    value: lift_value(value),
                    writable,
                },
                previous::Property::Accessor { get, set } => Property::Accessor {
                    get: get.map(Id::from_v12),
                    set: set.map(Id::from_v12),
                },
            },
        })
        .collect();
    Object {
        prototype: inherited.prototype.map(Id::from_v12),
        call: inherited.call,
        construct: inherited.construct,
        extensible: inherited.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

fn inherited_id(name: &str) -> Id {
    Id::from_v12(previous::intrinsic(name).expect("required v12 intrinsic"))
}

fn string_entry(name: &'static str, value: Value) -> OwnProperty {
    data_entry(Key::String(name), value)
}

fn tag_entry(tag: &'static str) -> OwnProperty {
    let iterator = previous::intrinsic("SetIteratorPrototype").expect("required v12 intrinsic");
    // The iterator prototype's sole symbol descriptor is Symbol.toStringTag.
    let symbol = previous::object(iterator)
        .own
        .iter()
        .find_map(|entry| match entry.key {
            Key::Symbol(symbol) => Some(symbol),
            Key::String(_) => None,
        })
        .expect("required v12 symbol");
    data_entry(Key::Symbol(symbol), Value::String(tag))
}

fn data_entry(key: Key, value: Value) -> OwnProperty {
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

fn function_entries(name: &'static str) -> Vec<OwnProperty> {
    vec![
        string_entry("length", Value::NumberBits(1.0_f64.to_bits())),
        string_entry("name", Value::String(name)),
    ]
}

// req: INTRINSIC-V13-SHAPE-1
fn added_object(added: Added) -> Object {
    use Added::{GeneratorFunctionPrototype, GeneratorPrototype, InertGeneratorFunction};
    use Dispatch::{Absent, Native, ThrowTypeError};

    let (prototype, call, construct, own) = match added {
        GeneratorPrototype => (
            inherited_id("Iterator.prototype"),
            Absent,
            Absent,
            vec![
                string_entry(
                    "constructor",
                    Value::Object(GeneratorFunctionPrototype.id()),
                ),
                string_entry("next", Value::Object(Added::Next.id())),
                string_entry("return", Value::Object(Added::Return.id())),
                string_entry("throw", Value::Object(Added::Throw.id())),
                tag_entry("Generator"),
            ],
        ),
        Added::Next => (
            inherited_id("Function.prototype"),
            Native,
            Absent,
            function_entries("next"),
        ),
        Added::Return => (
            inherited_id("Function.prototype"),
            Native,
            Absent,
            function_entries("return"),
        ),
        Added::Throw => (
            inherited_id("Function.prototype"),
            Native,
            Absent,
            function_entries("throw"),
        ),
        GeneratorFunctionPrototype => (
            inherited_id("Function.prototype"),
            Absent,
            Absent,
            vec![
                string_entry("constructor", Value::Object(InertGeneratorFunction.id())),
                string_entry("prototype", Value::Object(GeneratorPrototype.id())),
                tag_entry("GeneratorFunction"),
            ],
        ),
        InertGeneratorFunction => {
            let mut own = function_entries("GeneratorFunction");
            own.push(string_entry(
                "prototype",
                Value::Object(GeneratorFunctionPrototype.id()),
            ));
            (
                inherited_id("InertFunction"),
                ThrowTypeError,
                ThrowTypeError,
                own,
            )
        }
    };
    Object {
        prototype: Some(prototype),
        call,
        construct,
        extensible: false,
        own: Box::leak(own.into_boxed_slice()),
    }
}

struct Graph {
    ids: Vec<Id>,
    objects: Vec<Object>,
}

fn graph() -> &'static Graph {
    static GRAPH: OnceLock<Graph> = OnceLock::new();
    GRAPH.get_or_init(|| {
        // req: INTRINSIC-V13-ID-1
        let mut ids: Vec<_> = previous::objects()
            .iter()
            .copied()
            .map(Id::from_v12)
            .chain(Added::ALL.map(Added::id))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        let objects = ids
            .iter()
            .map(|id| match id.0 {
                Identity::Previous(id) => lift_object(id),
                Identity::Added(added) => added_object(added),
            })
            .collect();
        Graph { ids, objects }
    })
}

pub fn objects() -> &'static [Id] {
    &graph().ids
}

// req: INTRINSIC-V13-ID-1
fn index(name: &str) -> Option<usize> {
    objects()
        .binary_search_by(|id| id.name().as_bytes().cmp(name.as_bytes()))
        .ok()
}

pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).map(|index| objects()[index])
}

pub fn object(id: Id) -> &'static Object {
    &graph().objects[index(id.name()).expect("admitted v13 intrinsic")]
}

// req: INTRINSIC-V13-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|entry| {
        matches!(entry.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied()))
    })
}

pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| entry.key == Key::Symbol(key))
}

pub fn symbols() -> &'static [SymbolId] {
    previous::symbols()
}

pub fn symbol(name: &str) -> Option<SymbolId> {
    previous::symbol(name)
}

// req: INTRINSIC-V13-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v12().and_then(previous::scalar_slot)
}

// req: INTRINSIC-V13-SHAPE-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        previous::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    previous::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    previous::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    previous::GlobalValue::CompartmentConstructor => {
                        GlobalValue::CompartmentConstructor
                    }
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}

pub fn is_protected(name: &[u16]) -> bool {
    previous::is_protected(name)
}
