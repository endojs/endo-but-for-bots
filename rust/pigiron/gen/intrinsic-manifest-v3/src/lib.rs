#![forbid(unsafe_code)]

use std::sync::OnceLock;

use pigiron_intrinsic_manifest as base;
pub use pigiron_intrinsic_manifest::{Dispatch, Key, SymbolId};

// req: INTRINSIC-V3-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Shared(base::Id),
    Added(&'static str),
}

// req: INTRINSIC-V3-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        match self.0 {
            Identity::Shared(id) => id.name(),
            Identity::Added(name) => name,
        }
    }

    pub fn from_v2(id: base::Id) -> Self {
        Self(Identity::Shared(id))
    }

    pub fn as_v2(self) -> Option<base::Id> {
        match self.0 {
            Identity::Shared(id) => Some(id),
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

pub const PROFILE: &str = "locked-realm-bootstrap-v3";

// req: INTRINSIC-V3-ID-1
const ADDED: [&str; 7] = [
    "Map.prototype.clear",
    "Map.prototype.entries",
    "Map.prototype.forEach",
    "Map.prototype.keys",
    "Map.prototype.values",
    "MapIteratorPrototype",
    "MapIteratorPrototype.next",
];

// req: INTRINSIC-V3-CLOSED-1, INTRINSIC-V3-GLOBALS-1
fn lift_value(value: base::Value) -> Value {
    match value {
        base::Value::Undefined => Value::Undefined,
        base::Value::NumberBits(bits) => Value::NumberBits(bits),
        base::Value::String(value) => Value::String(value),
        base::Value::Object(id) => Value::Object(Id::from_v2(id)),
        base::Value::Symbol(id) => Value::Symbol(id),
    }
}

// req: INTRINSIC-V3-SHAPE-1, INTRINSIC-V3-CLOSED-1
fn lift_own(descriptor: &base::OwnProperty) -> OwnProperty {
    let property = match descriptor.property {
        base::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        base::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v2),
            set: set.map(Id::from_v2),
        },
    };
    OwnProperty {
        key: descriptor.key,
        enumerable: descriptor.enumerable,
        configurable: descriptor.configurable,
        property,
    }
}

// req: INTRINSIC-V3-SHAPE-1, INTRINSIC-V3-CLOSED-1
fn data(key: Key, value: Value) -> OwnProperty {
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

fn added_method(key: &'static str, name: &'static str) -> OwnProperty {
    data(Key::String(key), Value::Object(Id(Identity::Added(name))))
}

// req: INTRINSIC-V3-SHAPE-1, INTRINSIC-V3-ID-1
fn map_prototype_own(id: base::Id) -> Vec<OwnProperty> {
    let inherited_row = |key| {
        lift_own(
            base::v2::object(id)
                .own
                .iter()
                .find(|descriptor| descriptor.key == Key::String(key))
                .unwrap(),
        )
    };
    let iterator = base::v2::symbol("iterator").unwrap();
    let to_string_tag = base::v2::symbol("toStringTag").unwrap();
    vec![
        inherited_row("constructor"),
        added_method("clear", "Map.prototype.clear"),
        inherited_row("delete"),
        added_method("entries", "Map.prototype.entries"),
        added_method("forEach", "Map.prototype.forEach"),
        inherited_row("get"),
        inherited_row("has"),
        added_method("keys", "Map.prototype.keys"),
        inherited_row("set"),
        inherited_row("size"),
        added_method("values", "Map.prototype.values"),
        data(
            Key::Symbol(iterator),
            Value::Object(Id(Identity::Added("Map.prototype.entries"))),
        ),
        lift_own(base::v2::own_symbol(id, to_string_tag).unwrap()),
    ]
}

// req: INTRINSIC-V3-SHAPE-1
fn build_own(id: Id) -> Vec<OwnProperty> {
    match id.0 {
        Identity::Shared(shared) if id.name() == "Map.prototype" => map_prototype_own(shared),
        Identity::Shared(shared) => base::v2::object(shared).own.iter().map(lift_own).collect(),
        Identity::Added("MapIteratorPrototype") => vec![
            added_method("next", "MapIteratorPrototype.next"),
            data(
                Key::Symbol(base::v2::symbol("toStringTag").unwrap()),
                Value::String("Map Iterator"),
            ),
        ],
        Identity::Added(name) => {
            let (_, method) = name.rsplit_once('.').unwrap();
            let length = if method == "forEach" { 1.0_f64 } else { 0.0 };
            vec![
                data(Key::String("length"), Value::NumberBits(length.to_bits())),
                data(Key::String("name"), Value::String(method)),
            ]
        }
    }
}

// req: INTRINSIC-V3-ID-1
pub fn objects() -> &'static [Id] {
    static IDS: OnceLock<Vec<Id>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<_> = base::v2::objects()
            .iter()
            .copied()
            .map(Id::from_v2)
            .chain(ADDED.map(|name| Id(Identity::Added(name))))
            .collect();
        ids.sort_unstable_by_key(|id| id.name());
        ids
    })
}

fn object_index(name: &str) -> Result<usize, usize> {
    objects().binary_search_by(|id| id.name().cmp(name))
}

// req: INTRINSIC-V3-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    object_index(name).ok().map(|index| objects()[index])
}

// req: INTRINSIC-V3-SHAPE-1, INTRINSIC-V3-CLOSED-1
fn build_object(id: Id, own: &'static [OwnProperty]) -> Object {
    let (prototype, call, construct, extensible) = match id.0 {
        Identity::Shared(shared) => {
            let base = base::v2::object(shared);
            (
                base.prototype.map(Id::from_v2),
                base.call,
                base.construct,
                base.extensible,
            )
        }
        Identity::Added("MapIteratorPrototype") => (
            intrinsic("Iterator.prototype"),
            Dispatch::Absent,
            Dispatch::Absent,
            false,
        ),
        Identity::Added(_) => (
            intrinsic("Function.prototype"),
            Dispatch::Native,
            Dispatch::Absent,
            false,
        ),
    };
    Object {
        prototype,
        call,
        construct,
        extensible,
        own,
    }
}

// req: INTRINSIC-V3-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    static OWN: OnceLock<Vec<Vec<OwnProperty>>> = OnceLock::new();
    static METADATA: OnceLock<Vec<Object>> = OnceLock::new();
    let index = object_index(id.name()).expect("identity must belong to the selected manifest");
    let metadata = METADATA.get_or_init(|| {
        let rows = OWN.get_or_init(|| objects().iter().copied().map(build_own).collect());
        objects()
            .iter()
            .copied()
            .zip(rows)
            .map(|(id, own)| build_object(id, own))
            .collect()
    });
    &metadata[index]
}

// req: INTRINSIC-V3-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| match descriptor.key {
            Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
            Key::Symbol(_) => false,
        })
}

// req: INTRINSIC-V3-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|descriptor| descriptor.key == Key::Symbol(key))
}

// req: INTRINSIC-V3-GLOBALS-1
pub fn symbols() -> &'static [SymbolId] {
    base::v2::symbols()
}

// req: INTRINSIC-V3-GLOBALS-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    base::v2::symbol(name)
}

// req: INTRINSIC-V3-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    static GLOBALS: OnceLock<Vec<Global>> = OnceLock::new();
    GLOBALS.get_or_init(|| {
        base::v2::initial_globals()
            .iter()
            .map(|global| Global {
                name: global.name,
                value: match global.value {
                    base::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                    base::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                    base::GlobalValue::CompartmentConstructor => {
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

// req: INTRINSIC-V3-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    base::v2::is_protected(name)
}
