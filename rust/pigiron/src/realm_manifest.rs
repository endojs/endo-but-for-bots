//! Admission and descriptor access through the manifest selected by the Script profile.

use pigiron_intrinsic_manifest::{self as v1, v2};
use pigiron_intrinsic_manifest_v3 as v3;
use pigiron_intrinsic_manifest_v4 as v4;
use pigiron_intrinsic_manifest_v5 as v5;
use pigiron_intrinsic_manifest_v6 as v6;
use pigiron_intrinsic_manifest_v7 as v7;
use pigiron_intrinsic_manifest_v8 as v8;
use pigiron_intrinsic_manifest_v9 as v9;

use pigiron_intrinsic_manifest_v10 as v10;
use pigiron_intrinsic_manifest_v11 as v11;
use pigiron_intrinsic_manifest_v12 as v12;
use pigiron_intrinsic_manifest_v13 as v13;
use pigiron_intrinsic_manifest_v14 as v14;
use pigiron_intrinsic_manifest_v15 as v15;
use pigiron_intrinsic_manifest_v16 as v16;
use pigiron_intrinsic_manifest_v17 as v17;
use pigiron_intrinsic_manifest_v18 as v18;
use pigiron_intrinsic_manifest_v19 as v19;
use pigiron_intrinsic_manifest_v20 as v20;
use pigiron_intrinsic_manifest_v21 as v21;
use pigiron_intrinsic_manifest_v22 as v22;
use pigiron_intrinsic_manifest_v23 as v23;
use pigiron_intrinsic_manifest_v24 as v24;
use pigiron_intrinsic_manifest_v25 as v25;
use pigiron_intrinsic_manifest_v26 as v26;
use pigiron_intrinsic_manifest_v27 as v27;
use pigiron_intrinsic_manifest_v28 as v28;
use pigiron_intrinsic_manifest_v29 as v29;
use pigiron_intrinsic_manifest_v30 as v30;
use pigiron_intrinsic_manifest_v31 as v31;
use pigiron_intrinsic_manifest_v32 as v32;
use pigiron_intrinsic_manifest_v33 as v33;
use pigiron_intrinsic_manifest_v34 as v34;

pub(crate) use v1::{Dispatch, Key, SymbolId};
pub(crate) use v10::ScalarSlot;

/// The published wire name is the stable identity across manifest versions.
/// Construct it only from an ID admitted by a generated manifest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Id(&'static str);

impl Id {
    pub(crate) fn name(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Copy)]
pub(crate) enum RealmManifest {
    V1,
    V2,
    V3,
    V4,
    V5,
    V6,
    V7,
    V8,
    V9,
    V10,
    V11,
    V12,
    V13,
    V14,
    V15,
    V16,
    V17,
    V18,
    V19,
    V20,
    V21,
    V22,
    V23,
    V24,
    V25,
    V26,
    V27,
    V28,
    V29,
    V30,
    V31,
    V32,
    V33,
    V34,
}

// Each generated version owns its edge types. Convert only the requested row into the
// engine representation. Descriptor iteration keeps the immutable table in its original view.
pub(crate) enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

pub(crate) enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

pub(crate) struct OwnProperty {
    pub property: Property,
    pub configurable: bool,
    pub enumerable: bool,
}

pub(crate) enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

pub(crate) struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

pub(crate) struct ObjectShape {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    own: &'static dyn OwnKeys,
}

trait OwnKeys {
    fn len(&self) -> usize;
    fn key(&self, index: usize) -> (Key, bool);
}

impl ObjectShape {
    pub(crate) fn own_keys(&self) -> impl Iterator<Item = (Key, bool)> + '_ {
        (0..self.own.len()).map(|index| self.own.key(index))
    }
}

macro_rules! metadata_types {
    ($view:ident) => {
        impl From<$view::Id> for Id {
            fn from(id: $view::Id) -> Self {
                Self(id.name())
            }
        }

        impl From<$view::Value> for Value {
            fn from(value: $view::Value) -> Self {
                match value {
                    $view::Value::Undefined => Self::Undefined,
                    $view::Value::NumberBits(bits) => Self::NumberBits(bits),
                    $view::Value::String(text) => Self::String(text),
                    $view::Value::Symbol(symbol) => Self::Symbol(symbol),
                    $view::Value::Object(id) => Self::Object(id.into()),
                }
            }
        }

        impl From<&$view::OwnProperty> for OwnProperty {
            fn from(row: &$view::OwnProperty) -> Self {
                Self {
                    configurable: row.configurable,
                    enumerable: row.enumerable,
                    property: match row.property {
                        $view::Property::Data { value, writable } => Property::Data {
                            value: value.into(),
                            writable,
                        },
                        $view::Property::Accessor { get, set } => Property::Accessor {
                            get: get.map(Id::from),
                            set: set.map(Id::from),
                        },
                    },
                }
            }
        }

        impl OwnKeys for $view::Object {
            fn len(&self) -> usize {
                self.own.len()
            }
            fn key(&self, index: usize) -> (Key, bool) {
                let row = &self.own[index];
                (row.key, row.enumerable)
            }
        }

        impl From<&'static $view::Object> for ObjectShape {
            fn from(row: &'static $view::Object) -> Self {
                Self {
                    prototype: row.prototype.map(Id::from),
                    call: row.call,
                    construct: row.construct,
                    extensible: row.extensible,
                    own: row,
                }
            }
        }

        impl From<&$view::Global> for Global {
            fn from(row: &$view::Global) -> Self {
                Self {
                    name: row.name,
                    value: match row.value {
                        $view::GlobalValue::Static(value) => GlobalValue::Static(value.into()),
                        $view::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                        $view::GlobalValue::CompartmentConstructor => {
                            GlobalValue::CompartmentConstructor
                        }
                    },
                    writable: row.writable,
                    enumerable: row.enumerable,
                    configurable: row.configurable,
                }
            }
        }
    };
}

// V1 and V2 expose the same Rust types through different admission tables.
metadata_types!(v1);
metadata_types!(v3);
metadata_types!(v4);
metadata_types!(v5);
metadata_types!(v6);
metadata_types!(v7);
metadata_types!(v8);
metadata_types!(v9);
metadata_types!(v10);
metadata_types!(v11);
metadata_types!(v12);
metadata_types!(v13);
metadata_types!(v14);
metadata_types!(v15);
metadata_types!(v16);
metadata_types!(v17);
metadata_types!(v18);
metadata_types!(v19);
metadata_types!(v20);
metadata_types!(v21);
metadata_types!(v22);
metadata_types!(v23);
metadata_types!(v24);
metadata_types!(v25);
metadata_types!(v26);
metadata_types!(v27);
metadata_types!(v28);
metadata_types!(v29);
metadata_types!(v30);
metadata_types!(v31);
metadata_types!(v32);
metadata_types!(v33);
metadata_types!(v34);

macro_rules! selected_view {
    ($manifest:expr, |$view:ident| $query:expr) => {
        match $manifest {
            RealmManifest::V1 => {
                use v1 as $view;
                $query
            }
            RealmManifest::V2 => {
                use v2 as $view;
                $query
            }
            RealmManifest::V3 => {
                use v3 as $view;
                $query
            }
            RealmManifest::V4 => {
                use v4 as $view;
                $query
            }
            RealmManifest::V5 => {
                use v5 as $view;
                $query
            }
            RealmManifest::V6 => {
                use v6 as $view;
                $query
            }
            RealmManifest::V7 => {
                use v7 as $view;
                $query
            }
            RealmManifest::V8 => {
                use v8 as $view;
                $query
            }
            RealmManifest::V9 => {
                use v9 as $view;
                $query
            }
            RealmManifest::V10 => {
                use v10 as $view;
                $query
            }
            RealmManifest::V11 => {
                use v11 as $view;
                $query
            }
            RealmManifest::V12 => {
                use v12 as $view;
                $query
            }
            RealmManifest::V13 => {
                use v13 as $view;
                $query
            }
            RealmManifest::V14 => {
                use v14 as $view;
                $query
            }
            RealmManifest::V15 => {
                use v15 as $view;
                $query
            }
            RealmManifest::V16 => {
                use v16 as $view;
                $query
            }
            RealmManifest::V17 => {
                use v17 as $view;
                $query
            }
            RealmManifest::V18 => {
                use v18 as $view;
                $query
            }
            RealmManifest::V19 => {
                use v19 as $view;
                $query
            }
            // req: INTRINSIC-STRCCA-ID-1, STRCCA-ABI-1
            RealmManifest::V20 => {
                use v20 as $view;
                $query
            }
            // req: INTRINSIC-ARRCB-ID-1
            RealmManifest::V21 => {
                use v21 as $view;
                $query
            }
            // req: INTRINSIC-TA-SET-ID-1
            RealmManifest::V22 => {
                use v22 as $view;
                $query
            }
            // req: INTRINSIC-ARRAY-REDUCTION-ID-1
            RealmManifest::V23 => {
                use v23 as $view;
                $query
            }
            // req: INTRINSIC-FROM-CODE-POINT-ID-1
            RealmManifest::V24 => {
                use v24 as $view;
                $query
            }
            // req: INTRINSIC-ARRAY-STRING-ID-1
            RealmManifest::V25 => {
                use v25 as $view;
                $query
            }
            // req: INTRINSIC-BIGINT-OBJECT-ID-1
            RealmManifest::V26 => {
                use v26 as $view;
                $query
            }
            RealmManifest::V27 => {
                use v27 as $view;
                $query
            }
            RealmManifest::V28 => {
                use v28 as $view;
                $query
            }
            RealmManifest::V29 => {
                use v29 as $view;
                $query
            }
            RealmManifest::V30 => {
                use v30 as $view;
                $query
            }
            RealmManifest::V31 => {
                use v31 as $view;
                $query
            }
            RealmManifest::V32 => {
                use v32 as $view;
                $query
            }
            RealmManifest::V33 => {
                use v33 as $view;
                $query
            }
            RealmManifest::V34 => {
                use v34 as $view;
                $query
            }
        }
    };
}

impl RealmManifest {
    pub(crate) fn intrinsic(self, name: &str) -> Option<Id> {
        selected_view!(self, |view| view::intrinsic(name).map(Id::from))
    }
    pub(crate) fn scalar_slot(self, id: Id) -> Option<ScalarSlot> {
        match self {
            Self::V10 => v10::scalar_slot(v10::intrinsic(id.name())?),
            Self::V11 => v11::scalar_slot(v11::intrinsic(id.name())?),
            Self::V12 => v12::scalar_slot(v12::intrinsic(id.name())?),
            Self::V13 => v13::scalar_slot(v13::intrinsic(id.name())?),
            Self::V14 => v14::scalar_slot(v14::intrinsic(id.name())?),
            Self::V15 => v15::scalar_slot(v15::intrinsic(id.name())?),
            Self::V16 => v16::scalar_slot(v16::intrinsic(id.name())?),
            Self::V17 => v17::scalar_slot(v17::intrinsic(id.name())?),
            Self::V18 => v18::scalar_slot(v18::intrinsic(id.name())?),
            Self::V19 => v19::scalar_slot(v19::intrinsic(id.name())?),
            Self::V20 => v20::scalar_slot(v20::intrinsic(id.name())?),
            Self::V21 => v21::scalar_slot(v21::intrinsic(id.name())?),
            Self::V22 => v22::scalar_slot(v22::intrinsic(id.name())?),
            Self::V23 => v23::scalar_slot(v23::intrinsic(id.name())?),
            Self::V24 => v24::scalar_slot(v24::intrinsic(id.name())?),
            Self::V25 => v25::scalar_slot(v25::intrinsic(id.name())?),
            Self::V26 => v26::scalar_slot(v26::intrinsic(id.name())?),
            Self::V27 => v27::scalar_slot(v27::intrinsic(id.name())?),
            Self::V28 => v28::scalar_slot(v28::intrinsic(id.name())?),
            Self::V29 => v29::scalar_slot(v29::intrinsic(id.name())?),
            Self::V30 => v30::scalar_slot(v30::intrinsic(id.name())?),
            Self::V31 => v31::scalar_slot(v31::intrinsic(id.name())?),
            Self::V32 => v32::scalar_slot(v32::intrinsic(id.name())?),
            Self::V33 => v33::scalar_slot(v33::intrinsic(id.name())?),
            Self::V34 => v34::scalar_slot(v34::intrinsic(id.name())?),
            _ => None,
        }
    }
    pub(crate) fn symbol(self, name: &str) -> Option<SymbolId> {
        selected_view!(self, |view| view::symbol(name))
    }
    pub(crate) fn object(self, id: Id) -> Option<ObjectShape> {
        selected_view!(self, |view| Some(
            view::object(view::intrinsic(id.name())?).into()
        ))
    }
    pub(crate) fn own_string(self, id: Id, key: &[u16]) -> Option<OwnProperty> {
        selected_view!(self, |view| view::own_string(
            view::intrinsic(id.name())?,
            key
        )
        .map(OwnProperty::from))
    }
    pub(crate) fn own_symbol(self, id: Id, key: SymbolId) -> Option<OwnProperty> {
        selected_view!(self, |view| view::own_symbol(
            view::intrinsic(id.name())?,
            key
        )
        .map(OwnProperty::from))
    }
    pub(crate) fn initial_globals(self) -> impl ExactSizeIterator<Item = Global> {
        let len = selected_view!(self, |view| view::initial_globals().len());
        (0..len)
            .map(move |i| selected_view!(self, |view| Global::from(&view::initial_globals()[i])))
    }
    pub(crate) fn is_protected(self, name: &[u16]) -> bool {
        selected_view!(self, |view| view::is_protected(name))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "realm_manifest/object_enumeration_tests.rs"]
mod object_enumeration_tests;

#[cfg(test)]
#[path = "realm_manifest/string_code_units_tests.rs"]
mod string_code_units_tests;

#[cfg(test)]
mod tests {
    use super::*;

    // check: FINALIZE68-TUPLE-1, FINALIZE68-POINTS-1
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn finalization_registry_profile_selects_v34_metadata_in_isolation() {
        use crate::compiler::ScriptProfile;

        assert_eq!(v34::PROFILE, "locked-realm-bootstrap-v34");
        let old = ScriptProfile::WeakCollections67.manifest();
        let manifest = ScriptProfile::FinalizationRegistry68.manifest();
        let constructor = manifest.intrinsic("FinalizationRegistry").unwrap();
        let constructor_shape = manifest.object(constructor).unwrap();
        assert_eq!(
            constructor_shape.prototype.unwrap().name(),
            "Function.prototype"
        );
        assert_eq!(constructor_shape.call, Dispatch::Native);
        assert_eq!(constructor_shape.construct, Dispatch::Native);
        assert!(!constructor_shape.extensible);
        let prototype = manifest
            .intrinsic("FinalizationRegistry.prototype")
            .unwrap();
        let prototype_shape = manifest.object(prototype).unwrap();
        assert_eq!(
            prototype_shape.prototype.unwrap().name(),
            "Object.prototype"
        );
        assert_eq!(prototype_shape.call, Dispatch::Absent);
        assert_eq!(prototype_shape.construct, Dispatch::Absent);
        for (method, length) in [("register", 2.0f64), ("unregister", 1.0f64)] {
            let units = method.encode_utf16().collect::<Vec<_>>();
            let property = manifest.own_string(prototype, &units).unwrap();
            let Property::Data {
                value: Value::Object(id),
                writable: false,
            } = property.property
            else {
                panic!("incorrect prototype method descriptor");
            };
            assert!(!property.enumerable && !property.configurable);
            assert_eq!(
                id.name(),
                format!("FinalizationRegistry.prototype.{method}")
            );
            assert_eq!(manifest.object(id).unwrap().call, Dispatch::Native);
            assert!(old.object(id).is_none());
            let length_key = "length".encode_utf16().collect::<Vec<_>>();
            let property = manifest.own_string(id, &length_key).unwrap();
            assert!(matches!(property.property, Property::Data {
                value: Value::NumberBits(bits), writable: false,
            } if bits == length.to_bits()));
        }
        assert!(old.object(constructor).is_none());
        assert!(old.object(prototype).is_none());
        let global = manifest.initial_globals().last().unwrap();
        assert_eq!(
            manifest.initial_globals().len(),
            old.initial_globals().len() + 1
        );
        assert_eq!(global.name, "FinalizationRegistry");
        assert!(
            matches!(global.value, GlobalValue::Static(Value::Object(id)) if id == constructor)
        );
        assert!(!global.writable && !global.enumerable && !global.configurable);
        let name = global.name.encode_utf16().collect::<Vec<_>>();
        assert!(manifest.is_protected(&name));
        assert!(!old.is_protected(&name));
    }

    #[test]
    fn boxed_scalar_intrinsics_require_v10() {
        let manifest = RealmManifest::V10;
        let predecessor = RealmManifest::V9;
        for (name, expected) in [
            ("Boolean.prototype", ScalarSlot::BooleanData(false)),
            ("Number.prototype", ScalarSlot::NumberData(0)),
        ] {
            let id = manifest.intrinsic(name).unwrap();
            assert_eq!(manifest.scalar_slot(id), Some(expected));
            assert!(predecessor.intrinsic(name).is_none());
            assert!(predecessor.object(id).is_none());
            assert!(predecessor.scalar_slot(id).is_none());
        }
        for name in [
            "Number",
            "Boolean",
            "Number.isFinite",
            "Number.prototype.toString",
        ] {
            let id = manifest.intrinsic(name).unwrap();
            assert!(manifest.scalar_slot(id).is_none());
            assert!(predecessor.intrinsic(name).is_none());
        }
    }

    #[test]
    fn math_pow_is_frozen_and_admitted_only_by_v9() {
        let manifest = RealmManifest::V9;
        let predecessor = RealmManifest::V8;
        let math = manifest.intrinsic("Math").unwrap();
        let stored_name = String::from("Math.pow");
        let pow = manifest.intrinsic(&stored_name).unwrap();
        assert!(predecessor.intrinsic(&stored_name).is_none());
        assert!(predecessor.object(pow).is_none());

        let key = |name: &str| name.encode_utf16().collect::<Vec<_>>();
        for name in ["math.pow", "Math.POW", "Math.pow\0", "\u{feff}Math.pow"] {
            assert!(manifest.intrinsic(name).is_none());
        }

        let old_shape = predecessor.object(math).unwrap();
        let old_keys = old_shape.own_keys().collect::<Vec<_>>();
        let mut expected = old_keys.clone();
        let index = expected
            .iter()
            .position(|&(key, _)| key == Key::String("round"))
            .unwrap();
        assert_eq!(expected[index - 1].0, Key::String("min"));
        expected.insert(index, (Key::String("pow"), false));
        let math_shape = manifest.object(math).unwrap();
        assert_eq!(math_shape.own_keys().collect::<Vec<_>>(), expected);
        assert!(predecessor.own_string(math, &key("pow")).is_none());
        assert!(matches!(
            manifest.own_string(math, &key("pow")),
            Some(OwnProperty {
                property: Property::Data { value: Value::Object(id), writable: false },
                enumerable: false,
                configurable: false,
            }) if id == pow
        ));
        let mut invalid_key = key("pow");
        invalid_key.push(0xd800);
        assert!(manifest.own_string(math, &invalid_key).is_none());

        let pow_shape = manifest.object(pow).unwrap();
        assert_eq!(
            pow_shape.prototype,
            manifest.intrinsic("Function.prototype")
        );
        assert_eq!(pow_shape.call, Dispatch::Native);
        assert_eq!(pow_shape.construct, Dispatch::Absent);
        assert!(!pow_shape.extensible);
        assert_eq!(
            pow_shape.own_keys().collect::<Vec<_>>(),
            [(Key::String("length"), false), (Key::String("name"), false)]
        );
        for (name, expected) in [
            ("length", Value::NumberBits(2.0f64.to_bits())),
            ("name", Value::String("pow")),
        ] {
            let Some(OwnProperty {
                property:
                    Property::Data {
                        value,
                        writable: false,
                    },
                enumerable: false,
                configurable: false,
            }) = manifest.own_string(pow, &key(name))
            else {
                panic!("expected a frozen Math.pow {name} property");
            };
            match (value, expected) {
                (Value::NumberBits(actual), Value::NumberBits(expected)) => {
                    assert_eq!(actual, expected)
                }
                (Value::String(actual), Value::String(expected)) => assert_eq!(actual, expected),
                _ => panic!("unexpected value type for Math.pow {name}"),
            }
        }

        assert!(matches!(
            manifest.initial_globals().find(|global| global.name == "Math"),
            Some(Global { value: GlobalValue::Static(Value::Object(id)), .. }) if id == math
        ));
    }
}
