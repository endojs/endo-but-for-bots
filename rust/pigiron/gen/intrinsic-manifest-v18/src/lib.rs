#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v17 as v17;
use std::sync::OnceLock;

// req: INTRINSIC-V18-GLOBALS-1
pub use v17::{Dispatch, Key, ScalarSlot, SymbolId, symbol, symbols};

// req-none: INTRINSIC-V18-REALM-1 — Realm selection and native reference validation belong to the VM.

// req: INTRINSIC-V18-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v18";

// req: INTRINSIC-V18-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Predecessor(v17::Id),
    Added(Added),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Added {
    RegExp,
    Species,
    Prototype,
    Exec,
    DotAll,
    Flags,
    Global,
    HasIndices,
    IgnoreCase,
    Multiline,
    Source,
    Sticky,
    Unicode,
    UnicodeSets,
    Test,
    ToString,
}

impl Id {
    // req: INTRINSIC-V18-ID-1
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Predecessor(id) => id.name(),
            Identity::Added(added) => added.name(),
        }
    }

    // req: INTRINSIC-V18-ID-1
    pub fn from_v17(id: v17::Id) -> Self {
        Self(Identity::Predecessor(id))
    }

    // req: INTRINSIC-V18-ID-1
    pub fn as_v17(self) -> Option<v17::Id> {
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
    const ALL: [Self; 16] = [
        Self::RegExp,
        Self::Species,
        Self::Prototype,
        Self::Exec,
        Self::DotAll,
        Self::Flags,
        Self::Global,
        Self::HasIndices,
        Self::IgnoreCase,
        Self::Multiline,
        Self::Source,
        Self::Sticky,
        Self::Unicode,
        Self::UnicodeSets,
        Self::Test,
        Self::ToString,
    ];

    // req: INTRINSIC-V18-ID-1
    fn name(self) -> &'static str {
        match self {
            Self::RegExp => "RegExp",
            Self::Species => "RegExp.get [@@species]",
            Self::Prototype => "RegExp.prototype",
            Self::Exec => "RegExp.prototype.exec",
            Self::DotAll => "RegExp.prototype.get dotAll",
            Self::Flags => "RegExp.prototype.get flags",
            Self::Global => "RegExp.prototype.get global",
            Self::HasIndices => "RegExp.prototype.get hasIndices",
            Self::IgnoreCase => "RegExp.prototype.get ignoreCase",
            Self::Multiline => "RegExp.prototype.get multiline",
            Self::Source => "RegExp.prototype.get source",
            Self::Sticky => "RegExp.prototype.get sticky",
            Self::Unicode => "RegExp.prototype.get unicode",
            Self::UnicodeSets => "RegExp.prototype.get unicodeSets",
            Self::Test => "RegExp.prototype.test",
            Self::ToString => "RegExp.prototype.toString",
        }
    }

    fn id(self) -> Id {
        Id(Identity::Added(self))
    }

    fn value(self) -> Value {
        Value::Object(self.id())
    }

    fn function_metadata(self) -> Option<(f64, &'static str)> {
        match self {
            Self::RegExp => Some((2.0, "RegExp")),
            Self::Species => Some((0.0, "get [Symbol.species]")),
            Self::Prototype => None,
            Self::Exec => Some((1.0, "exec")),
            Self::DotAll => Some((0.0, "get dotAll")),
            Self::Flags => Some((0.0, "get flags")),
            Self::Global => Some((0.0, "get global")),
            Self::HasIndices => Some((0.0, "get hasIndices")),
            Self::IgnoreCase => Some((0.0, "get ignoreCase")),
            Self::Multiline => Some((0.0, "get multiline")),
            Self::Source => Some((0.0, "get source")),
            Self::Sticky => Some((0.0, "get sticky")),
            Self::Unicode => Some((0.0, "get unicode")),
            Self::UnicodeSets => Some((0.0, "get unicodeSets")),
            Self::Test => Some((1.0, "test")),
            Self::ToString => Some((0.0, "toString")),
        }
    }

    // req: INTRINSIC-V18-SHAPE-1
    fn shape(self) -> Object {
        use Added::*;
        use Dispatch::{Absent, Native};

        let data = |name, value| frozen_data(Key::String(name), value);
        let getter = |name, target| frozen_getter(Key::String(name), target);
        let (prototype, call, construct, own) = match self.function_metadata() {
            Some((length, name)) => {
                let mut own = vec![
                    data("length", Value::NumberBits(length.to_bits())),
                    data("name", Value::String(name)),
                ];
                let construct = if self == RegExp {
                    own.push(data("prototype", Prototype.value()));
                    let species = symbol("species").expect("registered species symbol");
                    own.push(frozen_getter(Key::Symbol(species), Species));
                    Native
                } else {
                    Absent
                };
                ("Function.prototype", Native, construct, own)
            }
            None => (
                "Object.prototype",
                Absent,
                Absent,
                vec![
                    data("constructor", RegExp.value()),
                    data("exec", Exec.value()),
                    getter("dotAll", DotAll),
                    getter("flags", Flags),
                    getter("global", Global),
                    getter("hasIndices", HasIndices),
                    getter("ignoreCase", IgnoreCase),
                    getter("multiline", Multiline),
                    getter("source", Source),
                    getter("sticky", Sticky),
                    data("test", Test.value()),
                    data("toString", ToString.value()),
                    getter("unicode", Unicode),
                    getter("unicodeSets", UnicodeSets),
                ],
            ),
        };
        let prototype = v17::intrinsic(prototype).expect("predecessor prototype");
        Object {
            prototype: Some(Id::from_v17(prototype)),
            call,
            construct,
            extensible: false,
            own: Box::leak(own.into_boxed_slice()),
        }
    }
}

fn frozen_getter(key: Key, getter: Added) -> OwnProperty {
    OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Accessor {
            get: Some(getter.id()),
            set: None,
        },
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

// req: INTRINSIC-V18-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v17::objects()
            .iter()
            .copied()
            .map(Id::from_v17)
            .chain(Added::ALL.map(Added::id))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

fn index(name: &str) -> Option<usize> {
    objects().binary_search_by_key(&name, |id| id.name()).ok()
}

// req: INTRINSIC-V18-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).map(|i| objects()[i])
}

fn lift_value(value: v17::Value) -> Value {
    match value {
        v17::Value::Undefined => Value::Undefined,
        v17::Value::NumberBits(bits) => Value::NumberBits(bits),
        v17::Value::String(string) => Value::String(string),
        v17::Value::Object(id) => Value::Object(Id::from_v17(id)),
        v17::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(own: &v17::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property: match own.property {
            v17::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v17::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v17),
                set: set.map(Id::from_v17),
            },
        },
    }
}

// req: INTRINSIC-V18-SHAPE-1
fn lift_object(id: v17::Id) -> Object {
    let shape = v17::object(id);
    let own: Box<[OwnProperty]> = shape.own.iter().map(lift_property).collect();
    Object {
        prototype: shape.prototype.map(Id::from_v17),
        call: shape.call,
        construct: shape.construct,
        extensible: shape.extensible,
        own: Box::leak(own),
    }
}

// req: INTRINSIC-V18-SHAPE-1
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

// req: INTRINSIC-V18-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(
        |own| matches!(own.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())),
    )
}

// req: INTRINSIC-V18-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|own| own.key == Key::Symbol(key))
}

// req: INTRINSIC-V18-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v17().and_then(v17::scalar_slot)
}

// req: INTRINSIC-V18-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v17::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v17::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v17::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v17::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .chain(std::iter::once(Global {
                name: Added::RegExp.name(),
                value: GlobalValue::Static(Added::RegExp.value()),
                writable: false,
                enumerable: false,
                configurable: false,
            }))
            .collect()
    })
}

// req: INTRINSIC-V18-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    Added::RegExp.name().encode_utf16().eq(name.iter().copied()) || v17::is_protected(name)
}
