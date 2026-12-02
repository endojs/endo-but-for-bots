#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest_v11 as v11;
pub use v11::{Dispatch, Key, ScalarSlot, SymbolId};

// req: INTRINSIC-V12-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v12";

// req: INTRINSIC-V12-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Inherited(v11::Id),
    SetMethod(SetMethod),
}

// req: INTRINSIC-V12-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum SetMethod {
    Difference,
    Intersection,
    IsDisjointFrom,
    IsSubsetOf,
    IsSupersetOf,
    SymmetricDifference,
    Union,
}

impl SetMethod {
    const ALL: [Self; 7] = [
        Self::Difference,
        Self::Intersection,
        Self::IsDisjointFrom,
        Self::IsSubsetOf,
        Self::IsSupersetOf,
        Self::SymmetricDifference,
        Self::Union,
    ];

    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Difference => ("Set.prototype.difference", "difference"),
            Self::Intersection => ("Set.prototype.intersection", "intersection"),
            Self::IsDisjointFrom => ("Set.prototype.isDisjointFrom", "isDisjointFrom"),
            Self::IsSubsetOf => ("Set.prototype.isSubsetOf", "isSubsetOf"),
            Self::IsSupersetOf => ("Set.prototype.isSupersetOf", "isSupersetOf"),
            Self::SymmetricDifference => {
                ("Set.prototype.symmetricDifference", "symmetricDifference")
            }
            Self::Union => ("Set.prototype.union", "union"),
        }
    }

    fn id(self) -> Id {
        Id(Identity::SetMethod(self))
    }
}

// req: INTRINSIC-V12-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Inherited(id) => id.name(),
            Identity::SetMethod(method) => method.names().0,
        }
    }

    pub fn from_v11(id: v11::Id) -> Self {
        Self(Identity::Inherited(id))
    }

    pub fn as_v11(self) -> Option<v11::Id> {
        match self.0 {
            Identity::Inherited(id) => Some(id),
            Identity::SetMethod(_) => None,
        }
    }
}

// req: INTRINSIC-V12-SHAPE-1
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

// req: INTRINSIC-V12-GLOBALS-1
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

// req: INTRINSIC-V12-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = v11::objects()
            .iter()
            .copied()
            .map(Id::from_v11)
            .chain(SetMethod::ALL.map(SetMethod::id))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

fn index(name: &str) -> Result<usize, usize> {
    objects().binary_search_by(|id| id.name().cmp(name))
}

// req: INTRINSIC-V12-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    index(name).ok().map(|position| objects()[position])
}

// req: INTRINSIC-V12-SHAPE-1, INTRINSIC-V12-GLOBALS-1
fn lift_value(value: v11::Value) -> Value {
    match value {
        v11::Value::Undefined => Value::Undefined,
        v11::Value::NumberBits(bits) => Value::NumberBits(bits),
        v11::Value::String(text) => Value::String(text),
        v11::Value::Object(id) => Value::Object(Id::from_v11(id)),
        v11::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V12-SHAPE-1
fn lift_own(own: &v11::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v11::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v11::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v11),
            set: set.map(Id::from_v11),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

// req: INTRINSIC-V12-SHAPE-1
fn frozen_data(name: &'static str, value: Value) -> OwnProperty {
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

// req: INTRINSIC-V12-SHAPE-1
fn set_prototype_own(inherited: &[v11::OwnProperty]) -> Vec<OwnProperty> {
    use SetMethod::*;
    let mut own = Vec::with_capacity(inherited.len() + SetMethod::ALL.len());
    for entry in inherited {
        let insert_before: &[SetMethod] = match entry.key {
            Key::String("entries") => &[Difference],
            Key::String("keys") => &[Intersection, IsDisjointFrom, IsSubsetOf, IsSupersetOf],
            Key::String("values") => &[SymmetricDifference, Union],
            _ => &[],
        };
        own.extend(
            insert_before
                .iter()
                .map(|method| frozen_data(method.names().1, Value::Object(method.id()))),
        );
        own.push(lift_own(entry));
    }
    own
}

// req: INTRINSIC-V12-SHAPE-1
fn own_properties(id: Id) -> Vec<OwnProperty> {
    match id.0 {
        Identity::Inherited(previous) => {
            let own = v11::object(previous).own;
            if previous.name() == "Set.prototype" {
                set_prototype_own(own)
            } else {
                own.iter().map(lift_own).collect()
            }
        }
        Identity::SetMethod(method) => vec![
            frozen_data("length", Value::NumberBits(1.0_f64.to_bits())),
            frozen_data("name", Value::String(method.names().1)),
        ],
    }
}

// req: INTRINSIC-V12-SHAPE-1
fn object_table() -> &'static [Object] {
    static OWN: OnceLock<Vec<Vec<OwnProperty>>> = OnceLock::new();
    static OBJECTS: OnceLock<Vec<Object>> = OnceLock::new();
    OBJECTS.get_or_init(|| {
        let ids = objects();
        let properties = OWN.get_or_init(|| ids.iter().copied().map(own_properties).collect());
        ids.iter()
            .zip(properties)
            .map(|(id, own)| match id.0 {
                Identity::Inherited(previous) => {
                    let inherited = v11::object(previous);
                    Object {
                        prototype: inherited.prototype.map(Id::from_v11),
                        call: inherited.call,
                        construct: inherited.construct,
                        extensible: inherited.extensible,
                        own,
                    }
                }
                Identity::SetMethod(_) => Object {
                    prototype: Some(Id::from_v11(
                        v11::intrinsic("Function.prototype").expect("v11 Function.prototype"),
                    )),
                    call: Dispatch::Native,
                    construct: Dispatch::Absent,
                    extensible: false,
                    own,
                },
            })
            .collect()
    })
}

// req: INTRINSIC-V12-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    &object_table()[index(id.name()).expect("admitted intrinsic ID")]
}

// req: INTRINSIC-V12-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| matches!(entry.key, Key::String(name) if name.encode_utf16().eq(key.iter().copied())))
}

// req: INTRINSIC-V12-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| entry.key == Key::Symbol(key))
}

// req: INTRINSIC-V12-SHAPE-1
pub fn scalar_slot(id: Id) -> Option<ScalarSlot> {
    id.as_v11().and_then(v11::scalar_slot)
}

// req: INTRINSIC-V12-SHAPE-1
pub fn symbols() -> &'static [SymbolId] {
    v11::symbols()
}

// req: INTRINSIC-V12-SHAPE-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    v11::symbol(name)
}

// req: INTRINSIC-V12-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        v11::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    v11::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    v11::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    v11::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
                },
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            })
            .collect()
    })
}

// req: INTRINSIC-V12-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    v11::is_protected(name)
}
