#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v16 as v16;
use std::sync::OnceLock;

pub use v16::{Dispatch, Key, ScalarSlot, SymbolId, is_protected, symbol, symbols};

pub const PROFILE: &str = "locked-realm-bootstrap-v17";

// req: INTRINSIC-V17-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Predecessor(v16::Id),
    Added(Added),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Added {
    AsyncIteratorPrototype,
    AsyncIteratorIdentity,
    AsyncGeneratorPrototype,
    AsyncGeneratorNext,
    AsyncGeneratorReturn,
    AsyncGeneratorThrow,
    AsyncGeneratorFunctionPrototype,
    InertAsyncGeneratorFunction,
}

impl Id {
    // req: INTRINSIC-V17-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Predecessor(id) => id.name(),
            Identity::Added(added) => added.name(),
        }
    }

    // req: INTRINSIC-V17-ID-1
    pub fn from_v16(id: v16::Id) -> Self {
        Self(Identity::Predecessor(id))
    }

    // req: INTRINSIC-V17-ID-1
    pub fn as_v16(self) -> Option<v16::Id> {
        match self.0 {
            Identity::Predecessor(id) => Some(id),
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

impl Added {
    const ALL: [Self; 8] = [
        Self::AsyncIteratorPrototype,
        Self::AsyncIteratorIdentity,
        Self::AsyncGeneratorPrototype,
        Self::AsyncGeneratorNext,
        Self::AsyncGeneratorReturn,
        Self::AsyncGeneratorThrow,
        Self::AsyncGeneratorFunctionPrototype,
        Self::InertAsyncGeneratorFunction,
    ];

    // req: INTRINSIC-V17-ID-1
    fn name(self) -> &'static str {
        match self {
            Self::AsyncIteratorPrototype => "AsyncIterator.prototype",
            Self::AsyncIteratorIdentity => "AsyncIterator.prototype[@@asyncIterator]",
            Self::AsyncGeneratorPrototype => "AsyncGenerator.prototype",
            Self::AsyncGeneratorNext => "AsyncGenerator.prototype.next",
            Self::AsyncGeneratorReturn => "AsyncGenerator.prototype.return",
            Self::AsyncGeneratorThrow => "AsyncGenerator.prototype.throw",
            Self::AsyncGeneratorFunctionPrototype => "AsyncGeneratorFunction.prototype",
            Self::InertAsyncGeneratorFunction => "InertAsyncGeneratorFunction",
        }
    }

    fn id(self) -> Id {
        Id(Identity::Added(self))
    }

    fn value(self) -> Value {
        Value::Object(self.id())
    }

    // req: INTRINSIC-V17-SHAPE-1
    fn shape(self) -> Object {
        use Added::*;
        use Dispatch::{Absent, Native, ThrowTypeError};
        use Value::{NumberBits, String};

        let predecessor = |name| Id::from_v16(v16::intrinsic(name).expect("predecessor identity"));
        let registered_symbol = |name| Key::Symbol(symbol(name).expect("registered symbol"));
        let data = |name, value| frozen_data(Key::String(name), value);
        let length = |n: f64| data("length", NumberBits(n.to_bits()));
        let name = |text| data("name", String(text));
        let tag = |text| frozen_data(registered_symbol("toStringTag"), String(text));

        let (prototype, call, construct, own) = match self {
            AsyncIteratorPrototype => (
                predecessor("Object.prototype"),
                Absent,
                Absent,
                vec![frozen_data(
                    registered_symbol("asyncIterator"),
                    AsyncIteratorIdentity.value(),
                )],
            ),
            AsyncIteratorIdentity => (
                predecessor("Function.prototype"),
                Native,
                Absent,
                vec![length(0.0), name("[Symbol.asyncIterator]")],
            ),
            AsyncGeneratorPrototype => (
                AsyncIteratorPrototype.id(),
                Absent,
                Absent,
                vec![
                    data("constructor", AsyncGeneratorFunctionPrototype.value()),
                    data("next", AsyncGeneratorNext.value()),
                    data("return", AsyncGeneratorReturn.value()),
                    data("throw", AsyncGeneratorThrow.value()),
                    tag("AsyncGenerator"),
                ],
            ),
            AsyncGeneratorNext | AsyncGeneratorReturn | AsyncGeneratorThrow => {
                let method = match self {
                    AsyncGeneratorNext => "next",
                    AsyncGeneratorReturn => "return",
                    _ => "throw",
                };
                (
                    predecessor("Function.prototype"),
                    Native,
                    Absent,
                    vec![length(1.0), name(method)],
                )
            }
            AsyncGeneratorFunctionPrototype => (
                predecessor("Function.prototype"),
                Absent,
                Absent,
                vec![
                    data("constructor", InertAsyncGeneratorFunction.value()),
                    data("prototype", AsyncGeneratorPrototype.value()),
                    tag("AsyncGeneratorFunction"),
                ],
            ),
            InertAsyncGeneratorFunction => (
                predecessor("InertFunction"),
                ThrowTypeError,
                ThrowTypeError,
                vec![
                    length(1.0),
                    name("AsyncGeneratorFunction"),
                    data("prototype", AsyncGeneratorFunctionPrototype.value()),
                ],
            ),
        };
        Object {
            prototype: Some(prototype),
            call,
            construct,
            extensible: false,
            own: Box::leak(own.into_boxed_slice()),
        }
    }
}

fn frozen_data(key: Key, value: Value) -> OwnProperty {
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

// req: INTRINSIC-V17-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v16::objects()
            .iter()
            .copied()
            .map(Id::from_v16)
            .chain(Added::ALL.map(Added::id))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

fn index(name: &str) -> Option<usize> {
    objects().binary_search_by_key(&name, |id| id.name()).ok()
}

// req: INTRINSIC-V17-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).map(|i| objects()[i])
}

fn lift_value(value: v16::Value) -> Value {
    match value {
        v16::Value::Undefined => Value::Undefined,
        v16::Value::NumberBits(bits) => Value::NumberBits(bits),
        v16::Value::String(string) => Value::String(string),
        v16::Value::Object(id) => Value::Object(Id::from_v16(id)),
        v16::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(own: &v16::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property: match own.property {
            v16::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v16::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v16),
                set: set.map(Id::from_v16),
            },
        },
    }
}

// req: INTRINSIC-V17-SHAPE-1
fn lift_object(id: v16::Id) -> Object {
    let shape = v16::object(id);
    let own: Box<[OwnProperty]> = shape.own.iter().map(lift_property).collect();
    Object {
        prototype: shape.prototype.map(Id::from_v16),
        call: shape.call,
        construct: shape.construct,
        extensible: shape.extensible,
        own: Box::leak(own),
    }
}

// req: INTRINSIC-V17-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    static SHAPES: OnceLock<Vec<Object>> = OnceLock::new();
    let shapes = SHAPES.get_or_init(|| {
        objects()
            .iter()
            .map(|id| match id.0 {
                Identity::Predecessor(id) => lift_object(id),
                Identity::Added(added) => added.shape(),
            })
            .collect()
    });
    &shapes[index(id.name()).expect("canonical identity")]
}

// req: INTRINSIC-V17-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |own| matches!(own.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-V17-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|own| own.key == Key::Symbol(key))
}

// req: INTRINSIC-V17-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v16().and_then(v16::scalar_slot)
}

// req: INTRINSIC-V17-SHAPE-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v16::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v16::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v16::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v16::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}
