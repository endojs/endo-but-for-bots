#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v22 as v22;

// req: INTRINSIC-ARRAY-REDUCTION-API-1
pub use v22::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-ARRAY-REDUCTION-API-1
pub const PROFILE: &str = "locked-realm-bootstrap-v23";

// req: INTRINSIC-ARRAY-REDUCTION-ID-1, INTRINSIC-ARRAY-REDUCTION-API-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v22::Id),
    Reduction(Reduction),
}

impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::Reduction(method) => method.names().0,
        }
    }

    pub fn from_v22(id: v22::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    pub fn as_v22(self) -> Option<v22::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::Reduction(_) => None,
        }
    }
}

// req: INTRINSIC-ARRAY-REDUCTION-API-1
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

// req: INTRINSIC-ARRAY-REDUCTION-SHAPE-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Reduction {
    Reduce,
    ReduceRight,
}

impl Reduction {
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Reduce => ("Array.prototype.reduce", "reduce"),
            Self::ReduceRight => ("Array.prototype.reduceRight", "reduceRight"),
        }
    }

    fn id(self) -> Id {
        Id(Identity::Reduction(self))
    }

    fn descriptor(self) -> OwnProperty {
        locked_data(self.names().1, Value::Object(self.id()))
    }

    fn object(self, function_prototype: Id) -> Object {
        Object {
            prototype: Some(function_prototype),
            call: Dispatch::Native,
            construct: Dispatch::Absent,
            extensible: false,
            own: Box::leak(Box::new([
                locked_data("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
                locked_data("name", Value::String(self.names().1)),
            ])),
        }
    }
}

const REDUCTIONS: [Reduction; 2] = [Reduction::Reduce, Reduction::ReduceRight];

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

// req: INTRINSIC-ARRAY-REDUCTION-ID-1
fn lift_value(value: v22::Value) -> Value {
    match value {
        v22::Value::Undefined => Value::Undefined,
        v22::Value::NumberBits(bits) => Value::NumberBits(bits),
        v22::Value::String(text) => Value::String(text),
        v22::Value::Object(id) => Value::Object(Id::from_v22(id)),
        v22::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_own(descriptor: &v22::OwnProperty) -> OwnProperty {
    let property = match descriptor.property {
        v22::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v22::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v22),
            set: set.map(Id::from_v22),
        },
    };
    OwnProperty {
        key: descriptor.key,
        enumerable: descriptor.enumerable,
        configurable: descriptor.configurable,
        property,
    }
}

fn lift_global(global: &v22::Global) -> Global {
    let value = match global.value {
        v22::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v22::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v22::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: global.name,
        value,
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

fn lift_object(id: v22::Id) -> Object {
    let inherited = v22::object(id);
    let mut own: Vec<_> = inherited.own.iter().map(lift_own).collect();
    // req: INTRINSIC-ARRAY-REDUCTION-SHAPE-1
    if id.name() == "Array.prototype" {
        let index = own
            .iter()
            .position(|descriptor| descriptor.key == Key::String("some"))
            .expect("v22 Array.prototype retains its own some property");
        own.splice(index..index, REDUCTIONS.map(Reduction::descriptor));
    }
    Object {
        prototype: inherited.prototype.map(Id::from_v22),
        call: inherited.call,
        construct: inherited.construct,
        extensible: inherited.extensible,
        own: Box::leak(own.into_boxed_slice()),
    }
}

struct Manifest {
    ids: Box<[Id]>,
    objects: Box<[Object]>,
    globals: Box<[Global]>,
}

impl Manifest {
    fn index(&self, name: &str) -> Option<usize> {
        self.ids.binary_search_by(|id| id.name().cmp(name)).ok()
    }
}

// req: INTRINSIC-ARRAY-REDUCTION-ID-1
fn manifest() -> &'static Manifest {
    static MANIFEST: OnceLock<Manifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        let mut ids: Vec<_> = v22::objects()
            .iter()
            .copied()
            .map(Id::from_v22)
            .chain(REDUCTIONS.map(Reduction::id))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());

        let function_prototype =
            Id::from_v22(v22::intrinsic("Function.prototype").expect("v22 Function.prototype"));
        let objects = ids
            .iter()
            .map(|id| match id.0 {
                Identity::Inherited(id) => lift_object(id),
                Identity::Reduction(method) => method.object(function_prototype),
            })
            .collect();

        Manifest {
            ids: ids.into_boxed_slice(),
            objects,
            globals: v22::initial_globals().iter().map(lift_global).collect(),
        }
    })
}

// req: INTRINSIC-ARRAY-REDUCTION-API-1
pub fn objects() -> &'static [Id] {
    &manifest().ids
}

pub fn intrinsic(name: &str) -> Option<Id> {
    let manifest = manifest();
    manifest.index(name).map(|index| manifest.ids[index])
}

pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    let index = manifest
        .index(id.name())
        .expect("reserved manifest identity");
    &manifest.objects[index]
}

pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |descriptor| matches!(descriptor.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| descriptor.key == Key::Symbol(key))
}

pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v22().and_then(v22::scalar_slot)
}

pub fn initial_globals() -> &'static [Global] {
    &manifest().globals
}

pub fn is_protected(name: &[u16]) -> bool {
    v22::is_protected(name)
}
