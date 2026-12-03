#![forbid(unsafe_code)]

// Compare the selected VM view against the qualified leaf API.
use pigiron_intrinsic_manifest_v19 as leaf;

use super::{Global, GlobalValue, Id, Key, ObjectShape, OwnProperty, Property, Value};
use crate::program_wire::ScriptProfile;

#[derive(Debug, Eq, PartialEq)]
enum Primitive {
    Undefined,
    Number(u64),
    String(&'static str),
    Object(&'static str),
    Symbol(&'static str),
}

fn vm_value(value: Value) -> Primitive {
    match value {
        Value::Undefined => Primitive::Undefined,
        Value::NumberBits(bits) => Primitive::Number(bits),
        Value::String(text) => Primitive::String(text),
        Value::Object(id) => Primitive::Object(id.name()),
        Value::Symbol(id) => Primitive::Symbol(id.name()),
    }
}

fn leaf_value(value: leaf::Value) -> Primitive {
    match value {
        leaf::Value::Undefined => Primitive::Undefined,
        leaf::Value::NumberBits(bits) => Primitive::Number(bits),
        leaf::Value::String(text) => Primitive::String(text),
        leaf::Value::Object(id) => Primitive::Object(id.name()),
        leaf::Value::Symbol(id) => Primitive::Symbol(id.name()),
    }
}

fn compare_property(vm: OwnProperty, leaf: &leaf::OwnProperty) -> bool {
    vm.enumerable == leaf.enumerable
        && vm.configurable == leaf.configurable
        && match (vm.property, leaf.property) {
            (
                Property::Data { value, writable },
                leaf::Property::Data {
                    value: expected,
                    writable: flag,
                },
            ) => writable == flag && vm_value(value) == leaf_value(expected),
            (
                Property::Accessor { get, set },
                leaf::Property::Accessor {
                    get: expected_get,
                    set: expected_set,
                },
            ) => {
                get.map(Id::name) == expected_get.map(leaf::Id::name)
                    && set.map(Id::name) == expected_set.map(leaf::Id::name)
            }
            _ => false,
        }
}

fn compare_shape(vm: ObjectShape, leaf: &'static leaf::Object) -> bool {
    vm.prototype.map(Id::name) == leaf.prototype.map(leaf::Id::name)
        && vm.call == leaf.call
        && vm.construct == leaf.construct
        && vm.extensible == leaf.extensible
        && vm
            .own_keys()
            .eq(leaf.own.iter().map(|row| (row.key, row.enumerable)))
}

fn compare_global(vm: Global, leaf: &leaf::Global) -> bool {
    vm.name == leaf.name
        && vm.writable == leaf.writable
        && vm.enumerable == leaf.enumerable
        && vm.configurable == leaf.configurable
        && match (vm.value, leaf.value) {
            (GlobalValue::Static(actual), leaf::GlobalValue::Static(expected)) => {
                vm_value(actual) == leaf_value(expected)
            }
            (GlobalValue::CompartmentGlobal, leaf::GlobalValue::CompartmentGlobal)
            | (GlobalValue::CompartmentConstructor, leaf::GlobalValue::CompartmentConstructor) => {
                true
            }
            _ => false,
        }
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn scm_02_all_rows_in_selected_vm_view() -> Result<(), &'static str> {
    let selected = ScriptProfile::from_id(45)
        .ok_or("specgraph assertion")?
        .manifest();
    for &leaf_id in leaf::objects() {
        let name = leaf_id.name();
        let id = selected.intrinsic(name).ok_or("specgraph assertion")?;
        let actual = selected.object(id).ok_or("specgraph assertion")?;
        let expected = leaf::object(leaf_id);
        if id.name() != name
            || Id::from(leaf_id) != id
            || !compare_shape(actual, expected)
            || !compare_shape(ObjectShape::from(expected), expected)
            || selected.scalar_slot(id) != leaf::scalar_slot(leaf_id)
        {
            return Err("specgraph assertion");
        }
        for row in expected.own {
            let actual = match row.key {
                Key::String(text) => {
                    selected.own_string(id, &text.encode_utf16().collect::<Vec<_>>())
                }
                Key::Symbol(symbol) => selected.own_symbol(id, symbol),
            }
            .ok_or("specgraph assertion")?;
            if !compare_property(actual, row) || !compare_property(OwnProperty::from(row), row) {
                return Err("specgraph assertion");
            }
            if let leaf::Property::Data { value, .. } = row.property {
                if vm_value(Value::from(value)) != leaf_value(value) {
                    return Err("specgraph assertion");
                }
            }
        }
        for &symbol in leaf::symbols() {
            if selected.own_symbol(id, symbol).is_some()
                != leaf::own_symbol(leaf_id, symbol).is_some()
            {
                return Err("specgraph assertion");
            }
        }
    }
    let globals = selected.initial_globals();
    if globals.len() != leaf::initial_globals().len() {
        return Err("specgraph assertion");
    }
    for (actual, expected) in globals.zip(leaf::initial_globals()) {
        if !compare_global(actual, expected) || !compare_global(Global::from(expected), expected) {
            return Err("specgraph assertion");
        }
    }
    for &symbol in leaf::symbols() {
        if selected.symbol(symbol.name()) != Some(symbol) {
            return Err("specgraph assertion");
        }
    }
    for name in [
        "String",
        "RegExp",
        "eval",
        "fromCharCode",
        "slice",
        "\u{feff}String",
        "String\0",
    ] {
        let units = name.encode_utf16().collect::<Vec<_>>();
        if selected.is_protected(&units) != leaf::is_protected(&units) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn scm_02_convert_accessor_slots_independently() -> Result<(), &'static str> {
    let getter = leaf::intrinsic("String.prototype.slice").ok_or("specgraph assertion")?;
    let setter = leaf::intrinsic("String.fromCharCode").ok_or("specgraph assertion")?;
    for (get, set) in [
        (None, None),
        (Some(getter), None),
        (None, Some(setter)),
        (Some(getter), Some(setter)),
    ] {
        let row = leaf::OwnProperty {
            key: Key::String("probe"),
            enumerable: true,
            configurable: false,
            property: leaf::Property::Accessor { get, set },
        };
        if !compare_property(OwnProperty::from(&row), &row) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
