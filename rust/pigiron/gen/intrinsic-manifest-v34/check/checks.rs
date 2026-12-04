#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v33 as v33;
use pigiron_intrinsic_manifest_v34::{
    self as v34,
    Dispatch::{Absent, Native, ThrowTypeError},
    Global, GlobalValue, Id, Key, Object, OwnProperty, Property, Value,
};

const CONSTRUCTOR: &str = "FinalizationRegistry";
const PROTOTYPE: &str = "FinalizationRegistry.prototype";
const REGISTER: &str = "FinalizationRegistry.prototype.register";
const UNREGISTER: &str = "FinalizationRegistry.prototype.unregister";
const ADDED: [&str; 4] = [CONSTRUCTOR, PROTOTYPE, REGISTER, UNREGISTER];

fn verdict(passes: bool) -> Result<(), &'static str> {
    if passes {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn lookup(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(name) => v34::own_string(id, &utf16(name)),
        Key::Symbol(symbol) => v34::own_symbol(id, symbol),
    }
}

// check: INTRINSIC-FINALIZATION-IDS-1
#[test]
fn enumerates_the_exact_canonical_union() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v33::objects().iter().map(|id| id.name()).collect();
    expected.extend(ADDED);
    expected.sort_unstable_by_key(|name| name.as_bytes());
    let ids = v34::objects();
    verdict(
        v34::PROFILE == "locked-realm-bootstrap-v34"
            && v33::objects().len() == 269
            && ids.len() == 273
            && ids
                .windows(2)
                .all(|pair| pair[0].name().as_bytes() < pair[1].name().as_bytes())
            && ids.iter().map(|id| id.name()).eq(expected)
            && ids.iter().copied().all(|id| {
                v34::intrinsic(id.name()) == Some(id)
                    && match v33::intrinsic(id.name()) {
                        Some(old) => id.as_v33() == Some(old) && Id::from_v33(old) == id,
                        None => ADDED.contains(&id.name()) && id.as_v33().is_none(),
                    }
            })
            && [
                "finalizationRegistry",
                "%FinalizationRegistry%",
                "FinalizationRegistry.prototype.cleanupSome",
                "FinalizationRegistry\0",
                "WeakRef",
            ]
            .iter()
            .all(|name| v34::intrinsic(name).is_none()),
    )
}

fn lift_value(value: v33::Value) -> Value {
    match value {
        v33::Value::Undefined => Value::Undefined,
        v33::Value::NumberBits(bits) => Value::NumberBits(bits),
        v33::Value::String(text) => Value::String(text),
        v33::Value::Object(id) => Value::Object(Id::from_v33(id)),
        v33::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_own(row: v33::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property: match row.property {
            v33::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            v33::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v33),
                set: set.map(Id::from_v33),
            },
        },
    }
}

fn lift_global(recipe: v33::Global) -> Global {
    Global {
        name: recipe.name,
        value: match recipe.value {
            v33::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v33::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v33::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: recipe.writable,
        enumerable: recipe.enumerable,
        configurable: recipe.configurable,
    }
}

// check: INTRINSIC-FINALIZATION-LIFT-1
#[test]
fn preserves_inherited_records_and_lookups() -> Result<(), &'static str> {
    let listed: &[v33::SymbolId] = v34::symbols();
    let find: fn(&str) -> Option<v33::SymbolId> = v34::symbol;
    verdict(
        listed == v33::symbols()
            && listed.iter().all(|id| find(id.name()) == Some(*id))
            && v33::objects().iter().copied().all(|old_id| {
                let id = Id::from_v33(old_id);
                let old = v33::object(old_id);
                let new = v34::object(id);
                new.prototype == old.prototype.map(Id::from_v33)
                    && new.call == old.call
                    && new.construct == old.construct
                    && new.extensible == old.extensible
                    && v34::scalar_slot(id) == v33::scalar_slot(old_id)
                    && new
                        .own
                        .iter()
                        .copied()
                        .eq(old.own.iter().copied().map(lift_own))
                    && old.own.iter().all(|row| {
                        let expected = Some(lift_own(*row));
                        lookup(id, row.key).copied() == expected
                            && match row.key {
                                Key::String(key) => {
                                    let mut probe = utf16(key);
                                    probe.push(0);
                                    v34::own_string(id, &probe).copied()
                                        == v33::own_string(old_id, &probe).copied().map(lift_own)
                                }
                                Key::Symbol(_) => true,
                            }
                    })
                    && listed.iter().all(|symbol| {
                        v34::own_symbol(id, *symbol).copied()
                            == v33::own_symbol(old_id, *symbol).copied().map(lift_own)
                    })
            })
            && v34::initial_globals()
                .get(..v33::initial_globals().len())
                .is_some_and(|prefix| {
                    prefix
                        .iter()
                        .copied()
                        .eq(v33::initial_globals().iter().copied().map(lift_global))
                }),
    )
}

fn frozen(key: Key, value: Value) -> OwnProperty {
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

fn string_row(key: &'static str, value: Value) -> OwnProperty {
    frozen(Key::String(key), value)
}

// check: INTRINSIC-FINALIZATION-SHAPE-1
#[test]
fn exposes_the_four_exact_finalization_registry_records() -> Result<(), &'static str> {
    let [
        Some(constructor),
        Some(prototype),
        Some(register),
        Some(unregister),
    ] = ADDED.map(v34::intrinsic)
    else {
        return verdict(false);
    };
    let function_proto = Id::from_v33(
        v33::intrinsic("Function.prototype").ok_or("v33 is missing Function.prototype")?,
    );
    let object_proto =
        Id::from_v33(v33::intrinsic("Object.prototype").ok_or("v33 is missing Object.prototype")?);
    let tag = v33::symbol("toStringTag").ok_or("v33 is missing Symbol.toStringTag")?;
    let iterator = v33::symbol("iterator").ok_or("v33 is missing Symbol.iterator")?;
    let constructor_rows = [
        string_row("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
        string_row("name", Value::String(CONSTRUCTOR)),
        string_row("prototype", Value::Object(prototype)),
    ];
    let prototype_rows = [
        string_row("constructor", Value::Object(constructor)),
        string_row("register", Value::Object(register)),
        string_row("unregister", Value::Object(unregister)),
        frozen(Key::Symbol(tag), Value::String(CONSTRUCTOR)),
    ];
    let register_rows = [
        string_row("length", Value::NumberBits(0x4000_0000_0000_0000)),
        string_row("name", Value::String("register")),
    ];
    let unregister_rows = [
        string_row("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
        string_row("name", Value::String("unregister")),
    ];

    verdict(
        [
            (
                constructor,
                function_proto,
                Native,
                Native,
                constructor_rows.as_slice(),
            ),
            (
                prototype,
                object_proto,
                Absent,
                Absent,
                prototype_rows.as_slice(),
            ),
            (
                register,
                function_proto,
                Native,
                Absent,
                register_rows.as_slice(),
            ),
            (
                unregister,
                function_proto,
                Native,
                Absent,
                unregister_rows.as_slice(),
            ),
        ]
        .into_iter()
        .all(|(id, expected_proto, call, construct, rows)| {
            let actual = v34::object(id);
            actual.prototype == Some(expected_proto)
                && actual.call == call
                && actual.construct == construct
                && !actual.extensible
                && actual.own == rows
                && v34::scalar_slot(id).is_none()
                && rows.iter().all(|row| lookup(id, row.key) == Some(row))
        }) && [
            "@@toStringTag",
            "toStringTag",
            "Symbol.toStringTag",
            "toString",
            "register\0",
        ]
        .iter()
        .all(|name| v34::own_string(prototype, &utf16(name)).is_none())
            && v34::own_string(prototype, &[0xd800]).is_none()
            && v34::own_symbol(prototype, iterator).is_none()
            && v34::own_symbol(constructor, tag).is_none(),
    )
}

// check: INTRINSIC-FINALIZATION-GLOBALS-1
#[test]
fn appends_one_static_recipe_and_extends_protection_by_exact_name() -> Result<(), &'static str> {
    let Some(constructor) = v34::intrinsic(CONSTRUCTOR) else {
        return verdict(false);
    };
    let old = v33::initial_globals();
    let new = v34::initial_globals();
    let expected = Global {
        name: CONSTRUCTOR,
        value: GlobalValue::Static(Value::Object(constructor)),
        writable: false,
        enumerable: false,
        configurable: false,
    };
    let added_name = utf16(CONSTRUCTOR);
    let preserves_protection =
        |name: &[u16]| v34::is_protected(name) == (name == added_name || v33::is_protected(name));
    verdict(
        old.len() == 39
            && new.len() == 40
            && new[..39]
                .iter()
                .copied()
                .eq(old.iter().copied().map(lift_global))
            && new[39] == expected
            && ["WeakMap", "WeakSet", CONSTRUCTOR]
                .iter()
                .all(|name| v34::is_protected(&utf16(name)))
            && [
                "finalizationRegistry",
                PROTOTYPE,
                "FinalizationRegistry\0",
                "WeakRef",
            ]
            .iter()
            .all(|name| !v34::is_protected(&utf16(name)))
            && v34::objects()
                .iter()
                .map(|id| id.name())
                .chain(old.iter().map(|recipe| recipe.name))
                .all(|name| {
                    let units = utf16(name);
                    (0..=units.len()).all(|index| {
                        preserves_protection(&units[..index])
                            && preserves_protection(&units[index..])
                            && [0, 0xd800, 0xffff].into_iter().all(|unit| {
                                let mut probe = units.clone();
                                probe.insert(index, unit);
                                preserves_protection(&probe)
                            })
                    })
                }),
    )
}

fn distinct(values: &[impl Eq]) -> bool {
    values
        .iter()
        .enumerate()
        .all(|(index, value)| values[index + 1..].iter().all(|other| value != other))
}

// check: INTRINSIC-FINALIZATION-EQUALITY-1
#[test]
fn compares_caller_constructed_values_and_properties_fieldwise() -> Result<(), &'static str> {
    let (Some(constructor), Some(prototype)) =
        (v34::intrinsic(CONSTRUCTOR), v34::intrinsic(PROTOTYPE))
    else {
        return verdict(false);
    };
    let tag = v33::symbol("toStringTag").ok_or("v33 is missing Symbol.toStringTag")?;
    let iterator = v33::symbol("iterator").ok_or("v33 is missing Symbol.iterator")?;
    let copied_name: &'static str = Box::leak(CONSTRUCTOR.to_owned().into_boxed_str());
    let data = |value, writable| Property::Data { value, writable };
    let accessor = |get, set| Property::Accessor { get, set };
    let row = string_row(CONSTRUCTOR, Value::String(CONSTRUCTOR));
    let copy = string_row(copied_name, Value::String(copied_name));
    let value = Value::String(CONSTRUCTOR);
    verdict(
        !std::ptr::eq(CONSTRUCTOR, copied_name)
            && value == Value::String(copied_name)
            && row == copy
            && distinct(&[
                Value::Undefined,
                Value::NumberBits(0),
                Value::NumberBits(0x8000_0000_0000_0000),
                Value::NumberBits(0x7ff8_0000_0000_0000),
                Value::NumberBits(0x7ff8_0000_0000_0001),
                value,
                Value::String(PROTOTYPE),
                Value::Object(constructor),
                Value::Object(prototype),
                Value::Symbol(tag),
                Value::Symbol(iterator),
            ])
            && Value::NumberBits(0x7ff8_0000_0000_0001) == Value::NumberBits(0x7ff8_0000_0000_0001)
            && distinct(&[
                data(value, false),
                data(value, true),
                data(Value::Undefined, false),
                accessor(None, None),
                accessor(Some(constructor), None),
                accessor(Some(prototype), None),
                accessor(None, Some(constructor)),
                accessor(None, Some(prototype)),
                accessor(Some(constructor), Some(prototype)),
            ])
            && accessor(Some(constructor), Some(prototype))
                == accessor(Some(constructor), Some(prototype))
            && distinct(&[
                row,
                OwnProperty {
                    key: Key::Symbol(tag),
                    ..row
                },
                OwnProperty {
                    key: Key::String(PROTOTYPE),
                    ..row
                },
                OwnProperty {
                    enumerable: true,
                    ..row
                },
                OwnProperty {
                    configurable: true,
                    ..row
                },
                OwnProperty {
                    property: accessor(None, None),
                    ..row
                },
            ]),
    )
}

// check: INTRINSIC-FINALIZATION-EQUALITY-1
#[test]
fn compares_object_records_by_ordered_contents_and_each_field() -> Result<(), &'static str> {
    let Some(constructor) = v34::intrinsic(CONSTRUCTOR) else {
        return verdict(false);
    };
    let Some(prototype) = v34::intrinsic(PROTOTYPE) else {
        return verdict(false);
    };
    let original = *v34::object(constructor);
    let first = original.own.to_vec();
    let mut reversed = first.clone();
    reversed.reverse();
    let rows = Box::leak(first.into_boxed_slice());
    let reversed = Box::leak(reversed.into_boxed_slice());
    verdict(
        !std::ptr::eq(original.own, rows)
            && original
                == Object {
                    own: rows,
                    ..original
                }
            && distinct(&[
                original,
                Object {
                    prototype: None,
                    ..original
                },
                Object {
                    prototype: Some(prototype),
                    ..original
                },
                Object {
                    call: Absent,
                    ..original
                },
                Object {
                    call: ThrowTypeError,
                    ..original
                },
                Object {
                    construct: Absent,
                    ..original
                },
                Object {
                    construct: ThrowTypeError,
                    ..original
                },
                Object {
                    extensible: !original.extensible,
                    ..original
                },
                Object {
                    own: reversed,
                    ..original
                },
                Object {
                    own: &rows[..rows.len().saturating_sub(1)],
                    ..original
                },
            ]),
    )
}

// check: INTRINSIC-FINALIZATION-EQUALITY-1
#[test]
fn compares_global_recipe_variants_values_and_fields() -> Result<(), &'static str> {
    let Some(original) = v34::initial_globals()
        .iter()
        .find(|recipe| recipe.name == CONSTRUCTOR)
        .copied()
    else {
        return verdict(false);
    };
    let copied_name: &'static str = Box::leak(CONSTRUCTOR.to_owned().into_boxed_str());
    let recipe_value = GlobalValue::Static(Value::String(CONSTRUCTOR));
    verdict(
        !std::ptr::eq(original.name, copied_name)
            && original
                == Global {
                    name: copied_name,
                    ..original
                }
            && recipe_value == GlobalValue::Static(Value::String(copied_name))
            && distinct(&[
                recipe_value,
                GlobalValue::Static(Value::String(PROTOTYPE)),
                GlobalValue::CompartmentGlobal,
                GlobalValue::CompartmentConstructor,
            ])
            && distinct(&[
                original,
                Global {
                    name: PROTOTYPE,
                    ..original
                },
                Global {
                    value: recipe_value,
                    ..original
                },
                Global {
                    value: GlobalValue::CompartmentGlobal,
                    ..original
                },
                Global {
                    value: GlobalValue::CompartmentConstructor,
                    ..original
                },
                Global {
                    writable: !original.writable,
                    ..original
                },
                Global {
                    enumerable: !original.enumerable,
                    ..original
                },
                Global {
                    configurable: !original.configurable,
                    ..original
                },
            ]),
    )
}
