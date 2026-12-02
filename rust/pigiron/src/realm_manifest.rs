//! Profile-specific admission and descriptor access for immutable intrinsic manifests.

use pigiron_intrinsic_manifest::{self as legacy, v2};
use pigiron_intrinsic_manifest_v3::{
    self as v3, Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, SymbolId, Value,
};

#[derive(Clone, Copy)]
pub(crate) enum RealmManifest {
    V1,
    V2,
    V3,
}

fn lift_value(value: legacy::Value) -> Value {
    match value {
        legacy::Value::Undefined => Value::Undefined,
        legacy::Value::NumberBits(bits) => Value::NumberBits(bits),
        legacy::Value::String(text) => Value::String(text),
        legacy::Value::Object(id) => Value::Object(Id::from_v2(id)),
        legacy::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_own(own: &legacy::OwnProperty) -> OwnProperty {
    let property = match own.property {
        legacy::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        legacy::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v2),
            set: set.map(Id::from_v2),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

/// Project metadata without copying a descriptor table when walking the prototype chain.
pub(crate) struct ObjectShape {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    own: Properties,
}

enum Properties {
    Legacy(&'static [legacy::OwnProperty]),
    V3(&'static [OwnProperty]),
}

impl ObjectShape {
    pub(crate) fn own_keys(&self) -> impl Iterator<Item = (Key, bool)> + '_ {
        let len = match self.own {
            Properties::Legacy(rows) => rows.len(),
            Properties::V3(rows) => rows.len(),
        };
        (0..len).map(|index| match self.own {
            Properties::Legacy(rows) => (rows[index].key, rows[index].enumerable),
            Properties::V3(rows) => (rows[index].key, rows[index].enumerable),
        })
    }
}

impl RealmManifest {
    pub(crate) fn intrinsic(self, name: &str) -> Option<Id> {
        match self {
            Self::V1 => legacy::intrinsic(name).map(Id::from_v2),
            Self::V2 => v2::intrinsic(name).map(Id::from_v2),
            Self::V3 => v3::intrinsic(name),
        }
    }

    pub(crate) fn symbol(self, name: &str) -> Option<SymbolId> {
        match self {
            Self::V1 => legacy::symbol(name),
            Self::V2 => v2::symbol(name),
            Self::V3 => v3::symbol(name),
        }
    }

    pub(crate) fn object(self, id: Id) -> Option<ObjectShape> {
        let id = self.intrinsic(id.name())?;
        let old = match self {
            Self::V1 => legacy::object(id.as_v2()?),
            Self::V2 => v2::object(id.as_v2()?),
            Self::V3 => {
                let row = v3::object(id);
                return Some(ObjectShape {
                    prototype: row.prototype,
                    call: row.call,
                    construct: row.construct,
                    extensible: row.extensible,
                    own: Properties::V3(row.own),
                });
            }
        };
        Some(ObjectShape {
            prototype: old.prototype.map(Id::from_v2),
            call: old.call,
            construct: old.construct,
            extensible: old.extensible,
            own: Properties::Legacy(old.own),
        })
    }

    pub(crate) fn own_string(self, id: Id, key: &[u16]) -> Option<OwnProperty> {
        match self {
            Self::V1 => legacy::own_string(id.as_v2()?, key).map(lift_own),
            Self::V2 => v2::own_string(id.as_v2()?, key).map(lift_own),
            Self::V3 => v3::own_string(id, key).copied(),
        }
    }

    pub(crate) fn own_symbol(self, id: Id, key: SymbolId) -> Option<OwnProperty> {
        match self {
            Self::V1 => legacy::own_symbol(id.as_v2()?, key).map(lift_own),
            Self::V2 => v2::own_symbol(id.as_v2()?, key).map(lift_own),
            Self::V3 => v3::own_symbol(id, key).copied(),
        }
    }

    pub(crate) fn initial_globals(self) -> impl ExactSizeIterator<Item = Global> {
        let legacy = match self {
            Self::V1 => Some(legacy::initial_globals()),
            Self::V2 => Some(v2::initial_globals()),
            Self::V3 => None,
        };
        let len = legacy.map_or_else(|| v3::initial_globals().len(), <[_]>::len);
        (0..len).map(move |index| {
            let Some(rows) = legacy else {
                return v3::initial_globals()[index];
            };
            let global = &rows[index];
            let value = match global.value {
                legacy::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                legacy::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                legacy::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
            };
            Global {
                name: global.name,
                value,
                writable: global.writable,
                enumerable: global.enumerable,
                configurable: global.configurable,
            }
        })
    }

    pub(crate) fn is_protected(self, name: &[u16]) -> bool {
        match self {
            Self::V1 => legacy::is_protected(name),
            Self::V2 => v2::is_protected(name),
            Self::V3 => v3::is_protected(name),
        }
    }
}
