#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v24 as v24;

// req: INTRINSIC-ARRAY-STRING-QUERY-1, INTRINSIC-ARRAY-STRING-GLOBALS-1
pub use v24::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req: INTRINSIC-ARRAY-STRING-QUERY-1
pub const PROFILE: &str = "locked-realm-bootstrap-v25";

// req: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-LIFT-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Prior(v24::Id),
    ArrayToString,
    TypedArrayJoin,
}

const ARRAY_TO_STRING: Id = Id(Identity::ArrayToString);
const TYPED_ARRAY_JOIN: Id = Id(Identity::TypedArrayJoin);

impl Id {
    // req: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-LIFT-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Prior(id) => id.name(),
            Identity::ArrayToString => "Array.prototype.toString",
            Identity::TypedArrayJoin => "TypedArray.prototype.join",
        }
    }

    // req: INTRINSIC-ARRAY-STRING-LIFT-1
    pub fn from_v24(id: v24::Id) -> Self {
        Self(Identity::Prior(id))
    }

    // req: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-LIFT-1
    pub fn as_v24(self) -> Option<v24::Id> {
        match self.0 {
            Identity::Prior(id) => Some(id),
            Identity::ArrayToString | Identity::TypedArrayJoin => None,
        }
    }
}

// req: INTRINSIC-ARRAY-STRING-QUERY-1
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

// req: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-QUERY-1
struct Manifest {
    ids: Box<[Id]>,
    objects: Box<[Object]>,
    globals: Box<[Global]>,
}

impl Manifest {
    fn index(&self, name: &str) -> Option<usize> {
        self.ids.binary_search_by_key(&name, |id| id.name()).ok()
    }
}

// req: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-LIFT-1, INTRINSIC-ARRAY-STRING-GLOBALS-1
fn manifest() -> &'static Manifest {
    static MANIFEST: OnceLock<Manifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        let mut ids: Vec<_> = v24::objects().iter().copied().map(Id::from_v24).collect();
        ids.extend([ARRAY_TO_STRING, TYPED_ARRAY_JOIN]);
        ids.sort_unstable_by_key(|id| id.name());

        let function_prototype = Id::from_v24(
            v24::intrinsic("Function.prototype").expect("inherited Function.prototype"),
        );
        let objects = ids
            .iter()
            .map(|id| match id.0 {
                Identity::Prior(prior) => lift_object(id.name(), v24::object(prior)),
                Identity::ArrayToString => callable(function_prototype, "toString", 0),
                Identity::TypedArrayJoin => callable(function_prototype, "join", 1.0f64.to_bits()),
            })
            .collect();
        Manifest {
            ids: ids.into_boxed_slice(),
            objects,
            globals: v24::initial_globals().iter().map(lift_global).collect(),
        }
    })
}

// req: INTRINSIC-ARRAY-STRING-LIFT-1, INTRINSIC-ARRAY-STRING-GLOBALS-1
fn lift_value(value: v24::Value) -> Value {
    match value {
        v24::Value::Undefined => Value::Undefined,
        v24::Value::NumberBits(bits) => Value::NumberBits(bits),
        v24::Value::String(name) => Value::String(name),
        v24::Value::Object(id) => Value::Object(Id::from_v24(id)),
        v24::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-ARRAY-STRING-LIFT-1
fn lift_property(own: &v24::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v24::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v24::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v24),
            set: set.map(Id::from_v24),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

// req: INTRINSIC-ARRAY-STRING-ALIAS-1
fn insert_before(own: &mut Vec<OwnProperty>, anchor: &'static str, property: OwnProperty) {
    let index = own
        .iter()
        .position(|entry| entry.key == Key::String(anchor))
        .expect("inherited insertion anchor");
    own.insert(index, property);
}

// req: INTRINSIC-ARRAY-STRING-LIFT-1, INTRINSIC-ARRAY-STRING-ALIAS-1
fn lift_object(name: &'static str, object: &v24::Object) -> Object {
    let mut own: Vec<_> = object.own.iter().map(lift_property).collect();
    match name {
        "Array.prototype" => {
            insert_before(
                &mut own,
                "values",
                locked_data("toString", Value::Object(ARRAY_TO_STRING)),
            );
        }
        "TypedArray.prototype" => {
            insert_before(
                &mut own,
                "keys",
                locked_data("join", Value::Object(TYPED_ARRAY_JOIN)),
            );
            insert_before(
                &mut own,
                "values",
                locked_data("toString", Value::Object(ARRAY_TO_STRING)),
            );
        }
        _ => {}
    }
    Object {
        prototype: object.prototype.map(Id::from_v24),
        call: object.call,
        construct: object.construct,
        extensible: object.extensible,
        own: own.leak(),
    }
}

// req: INTRINSIC-ARRAY-STRING-SHAPE-1, INTRINSIC-ARRAY-STRING-ALIAS-1
fn locked_data(name: &'static str, value: Value) -> OwnProperty {
    OwnProperty {
        key: Key::String(name),
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    }
}

// req: INTRINSIC-ARRAY-STRING-SHAPE-1
fn callable(function_prototype: Id, name: &'static str, length: u64) -> Object {
    let own = Box::new([
        locked_data("length", Value::NumberBits(length)),
        locked_data("name", Value::String(name)),
    ]);
    Object {
        prototype: Some(function_prototype),
        call: Dispatch::Native,
        construct: Dispatch::Absent,
        extensible: false,
        own: Box::leak(own),
    }
}

// req: INTRINSIC-ARRAY-STRING-GLOBALS-1
fn lift_global(global: &v24::Global) -> Global {
    Global {
        name: global.name,
        value: match global.value {
            v24::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v24::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v24::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

// req: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-QUERY-1
pub fn objects() -> &'static [Id] {
    &manifest().ids
}

// req: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-QUERY-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let manifest = manifest();
    manifest.index(name).map(|index| manifest.ids[index])
}

// req: INTRINSIC-ARRAY-STRING-QUERY-1
pub fn object(id: Id) -> &'static Object {
    let manifest = manifest();
    &manifest.objects[manifest.index(id.name()).expect("registered intrinsic")]
}

// req: INTRINSIC-ARRAY-STRING-QUERY-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |own| matches!(own.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-ARRAY-STRING-QUERY-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|own| own.key == Key::Symbol(key))
}

// req: INTRINSIC-ARRAY-STRING-LIFT-1, INTRINSIC-ARRAY-STRING-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v24().and_then(v24::scalar_slot)
}

// req: INTRINSIC-ARRAY-STRING-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    &manifest().globals
}

// req: INTRINSIC-ARRAY-STRING-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v24::is_protected(name)
}
