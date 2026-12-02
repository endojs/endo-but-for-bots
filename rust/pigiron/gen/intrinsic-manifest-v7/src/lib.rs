#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v6 as v6;
use std::sync::OnceLock;

pub use v6::{Dispatch, Key, SymbolId};

// req-none: INTRINSIC-V7-HOST-1 — All metadata is fixed or lifted from the predecessor using safe standard-library memory, with no explicit platform service.

pub const PROFILE: &str = "locked-realm-bootstrap-v7";

// req: INTRINSIC-V7-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Shared(v6::Id),
    Math,
    Method(usize),
}

const MATH: Id = Id(Identity::Math);

impl Id {
    // req: INTRINSIC-V7-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Shared(id) => id.name(),
            Identity::Math => "Math",
            Identity::Method(index) => METHODS[index].identity,
        }
    }

    // req: INTRINSIC-V7-ID-1
    pub fn from_v6(id: v6::Id) -> Self {
        Self(Identity::Shared(id))
    }

    // req: INTRINSIC-V7-ID-1
    pub fn as_v6(self) -> Option<v6::Id> {
        match self.0 {
            Identity::Shared(id) => Some(id),
            _ => None,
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

const fn frozen(key: Key, value: Value) -> OwnProperty {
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

struct Method {
    identity: &'static str,
    key: &'static str,
    own: [OwnProperty; 2],
    object: OnceLock<Object>,
}

impl Method {
    const fn new(identity: &'static str, key: &'static str, length_bits: u64) -> Self {
        Self {
            identity,
            key,
            own: [
                frozen(Key::String("length"), Value::NumberBits(length_bits)),
                frozen(Key::String("name"), Value::String(key)),
            ],
            object: OnceLock::new(),
        }
    }

    // req: INTRINSIC-V7-SHAPE-1, INTRINSIC-V7-GRAPH-1
    fn object(&'static self) -> &'static Object {
        self.object.get_or_init(|| Object {
            prototype: Some(shared("Function.prototype")),
            call: Dispatch::Native,
            construct: Dispatch::Absent,
            extensible: false,
            own: &self.own,
        })
    }
}

const ONE: u64 = 0x3ff0_0000_0000_0000;
const TWO: u64 = 0x4000_0000_0000_0000;

// req: INTRINSIC-V7-ID-1, INTRINSIC-V7-SHAPE-1
static METHODS: [Method; 13] = [
    Method::new("Math.abs", "abs", ONE),
    Method::new("Math.ceil", "ceil", ONE),
    Method::new("Math.clz32", "clz32", ONE),
    Method::new("Math.floor", "floor", ONE),
    Method::new("Math.fround", "fround", ONE),
    Method::new("Math.f16round", "f16round", ONE),
    Method::new("Math.imul", "imul", TWO),
    Method::new("Math.max", "max", TWO),
    Method::new("Math.min", "min", TWO),
    Method::new("Math.round", "round", ONE),
    Method::new("Math.sign", "sign", ONE),
    Method::new("Math.sqrt", "sqrt", ONE),
    Method::new("Math.trunc", "trunc", ONE),
];

// req: INTRINSIC-V7-SHAPE-1
const CONSTANTS: [(&str, u64); 8] = [
    ("E", 0x4005_bf0a_8b14_5769),
    ("LN10", 0x4002_6bb1_bbb5_5516),
    ("LN2", 0x3fe6_2e42_fefa_39ef),
    ("LOG10E", 0x3fdb_cb7b_1526_e50e),
    ("LOG2E", 0x3ff7_1547_652b_82fe),
    ("PI", 0x4009_21fb_5444_2d18),
    ("SQRT1_2", 0x3fe6_a09e_667f_3bcd),
    ("SQRT2", 0x3ff6_a09e_667f_3bcd),
];

fn shared(name: &str) -> Id {
    Id::from_v6(v6::intrinsic(name).expect("required canonical predecessor identity"))
}

// req: INTRINSIC-V7-SHAPE-1, INTRINSIC-V7-GRAPH-1
fn math() -> &'static Object {
    static OWN: OnceLock<Vec<OwnProperty>> = OnceLock::new();
    static OBJECT: OnceLock<Object> = OnceLock::new();

    OBJECT.get_or_init(|| Object {
        prototype: Some(shared("Object.prototype")),
        call: Dispatch::Absent,
        construct: Dispatch::Absent,
        extensible: false,
        own: OWN.get_or_init(|| {
            let mut rows = Vec::with_capacity(CONSTANTS.len() + METHODS.len() + 1);
            rows.extend(
                CONSTANTS
                    .iter()
                    .map(|&(key, bits)| frozen(Key::String(key), Value::NumberBits(bits))),
            );
            rows.extend(METHODS.iter().enumerate().map(|(index, method)| {
                frozen(
                    Key::String(method.key),
                    Value::Object(Id(Identity::Method(index))),
                )
            }));
            rows.push(frozen(
                Key::Symbol(v6::symbol("toStringTag").expect("predecessor toStringTag")),
                Value::String("Math"),
            ));
            rows
        }),
    })
}

// req: INTRINSIC-V7-ID-1
pub fn objects() -> &'static [Id] {
    static OBJECTS: OnceLock<Vec<Id>> = OnceLock::new();
    OBJECTS.get_or_init(|| {
        let mut ids = Vec::with_capacity(v6::objects().len() + METHODS.len() + 1);
        ids.extend(v6::objects().iter().copied().map(Id::from_v6));
        ids.push(MATH);
        ids.extend((0..METHODS.len()).map(|index| Id(Identity::Method(index))));
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

// req: INTRINSIC-V7-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    if name == "Math" {
        return Some(MATH);
    }
    if name.starts_with("Math.") {
        return METHODS
            .iter()
            .position(|method| method.identity == name)
            .map(|index| Id(Identity::Method(index)));
    }
    v6::intrinsic(name).map(Id::from_v6)
}

// req: INTRINSIC-V7-GRAPH-1
fn lift_value(value: v6::Value) -> Value {
    match value {
        v6::Value::Undefined => Value::Undefined,
        v6::Value::NumberBits(bits) => Value::NumberBits(bits),
        v6::Value::String(text) => Value::String(text),
        v6::Value::Object(id) => Value::Object(Id::from_v6(id)),
        v6::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V7-GRAPH-1
fn lift_own(row: &v6::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property: match row.property {
            v6::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v6::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v6),
                set: set.map(Id::from_v6),
            },
        },
    }
}

#[derive(Default)]
struct SharedRow {
    own: OnceLock<Vec<OwnProperty>>,
    shape: OnceLock<Object>,
}

// req: INTRINSIC-V7-GRAPH-1
fn object_from_v6(id: v6::Id) -> &'static Object {
    static SHARED: OnceLock<Vec<SharedRow>> = OnceLock::new();

    let predecessor_ids = v6::objects();
    let index = predecessor_ids
        .binary_search_by_key(&id.name(), |candidate| candidate.name())
        .expect("predecessor enumeration contains its identity");
    let rows = SHARED.get_or_init(|| {
        (0..predecessor_ids.len())
            .map(|_| SharedRow::default())
            .collect()
    });
    let row = &rows[index];
    row.shape.get_or_init(|| {
        let original = v6::object(id);
        Object {
            prototype: original.prototype.map(Id::from_v6),
            call: original.call,
            construct: original.construct,
            extensible: original.extensible,
            own: row
                .own
                .get_or_init(|| original.own.iter().map(lift_own).collect()),
        }
    })
}

// req: INTRINSIC-V7-SHAPE-1, INTRINSIC-V7-GRAPH-1
pub fn object(id: Id) -> &'static Object {
    match id.0 {
        Identity::Shared(id) => object_from_v6(id),
        Identity::Math => math(),
        Identity::Method(index) => METHODS[index].object(),
    }
}

// req: INTRINSIC-V7-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|row| match row.key {
        Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-V7-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|row| row.key == Key::Symbol(key))
}

// req: INTRINSIC-V7-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    v6::symbols()
}

// req: INTRINSIC-V7-GLOBALS-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    v6::symbol(name)
}

// req: INTRINSIC-V7-GRAPH-1
fn lift_global(row: &v6::Global) -> Global {
    Global {
        name: row.name,
        writable: row.writable,
        enumerable: row.enumerable,
        configurable: row.configurable,
        value: match row.value {
            v6::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v6::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v6::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
    }
}

// req: INTRINSIC-V7-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        let mut globals: Vec<_> = v6::initial_globals().iter().map(lift_global).collect();
        let index = globals
            .iter()
            .position(|global| global.name == "Object")
            .expect("predecessor Object global");
        globals.insert(
            index,
            Global {
                name: "Math",
                value: GlobalValue::Static(Value::Object(MATH)),
                writable: false,
                enumerable: false,
                configurable: false,
            },
        );
        globals
    })
}

// req: INTRINSIC-V7-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    "Math".encode_utf16().eq(name.iter().copied()) || v6::is_protected(name)
}
