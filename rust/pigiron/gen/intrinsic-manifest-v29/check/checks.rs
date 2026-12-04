#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};

use pigiron_intrinsic_manifest_v28 as v28;
use pigiron_intrinsic_manifest_v29 as v29;
use v29::{Dispatch, Global, GlobalValue, Id, Key, Object, OwnProperty, Property, Value};

const FAILURE: &str = "specgraph assertion";

// Rows extracted from INTRINSIC-PROXY-REFLECT-1, in descriptor order.
// The last column records whether the method was introduced in this revision.
const REFLECT_METHODS: [(&str, u32, bool); 13] = [
    ("apply", 3, false),
    ("construct", 2, false),
    ("defineProperty", 3, true),
    ("deleteProperty", 2, true),
    ("get", 2, true),
    ("getOwnPropertyDescriptor", 2, true),
    ("getPrototypeOf", 1, true),
    ("has", 2, true),
    ("isExtensible", 1, true),
    ("ownKeys", 1, false),
    ("preventExtensions", 1, true),
    ("set", 3, true),
    ("setPrototypeOf", 2, true),
];

fn check(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(FAILURE)
}

fn required_id(name: &str) -> Result<Id, &'static str> {
    v29::intrinsic(name).ok_or(FAILURE)
}

fn required_old_id(name: &str) -> Result<v28::Id, &'static str> {
    v28::intrinsic(name).ok_or("required v28 intrinsic is missing")
}

fn added_names() -> Vec<String> {
    ["Proxy", "Proxy.revocable"]
        .into_iter()
        .map(str::to_owned)
        .chain(
            REFLECT_METHODS
                .iter()
                .filter(|(_, _, added)| *added)
                .map(|(key, _, _)| format!("Reflect.{key}")),
        )
        .collect()
}

fn lift_value(value: v28::Value) -> Value {
    match value {
        v28::Value::Undefined => Value::Undefined,
        v28::Value::NumberBits(bits) => Value::NumberBits(bits),
        v28::Value::String(text) => Value::String(text),
        v28::Value::Object(id) => Value::Object(Id::from_v28(id)),
        v28::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(row: &v28::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v28::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v28::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v28),
            set: set.map(Id::from_v28),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

fn lift_global(recipe: &v28::Global) -> Global {
    let value = match recipe.value {
        v28::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v28::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v28::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: recipe.name,
        value,
        writable: recipe.writable,
        enumerable: recipe.enumerable,
        configurable: recipe.configurable,
    }
}

fn locked_data(key: Key, value: Value) -> OwnProperty {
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

fn function_own(name: &'static str, length: u32) -> [OwnProperty; 2] {
    [
        locked_data(
            Key::String("length"),
            Value::NumberBits(f64::from(length).to_bits()),
        ),
        locked_data(Key::String("name"), Value::String(name)),
    ]
}

fn check_method(id: Id, name: &'static str, length: u32) -> Result<(), &'static str> {
    let method = v29::object(id);
    check(method.prototype == Some(required_id("Function.prototype")?))?;
    check(method.call == Dispatch::Native)?;
    check(method.construct == Dispatch::Absent)?;
    check(!method.extensible)?;
    check(v29::scalar_slot(id).is_none())?;
    check(method.own == function_own(name, length).as_slice())
}

fn units(key: &str) -> Vec<u16> {
    key.encode_utf16().collect()
}

fn text_neighbors(name: &str) -> [String; 9] {
    [
        format!("{name}\0"),
        format!("{name}\0suffix"),
        format!("prefix{name}"),
        format!("{name}suffix"),
        format!("\u{feff}{name}"),
        format!("{name}\u{feff}"),
        name.chars().skip(1).collect(),
        name.chars()
            .take(name.chars().count().saturating_sub(1))
            .collect(),
        name.chars()
            .map(|c| {
                if c.is_ascii_uppercase() {
                    c.to_ascii_lowercase()
                } else {
                    c.to_ascii_uppercase()
                }
            })
            .collect(),
    ]
}

fn unit_neighbors(name: &str) -> Vec<Vec<u16>> {
    let mut neighbors: Vec<_> = text_neighbors(name)
        .iter()
        .map(|name| units(name))
        .collect();
    let code_units = units(name);
    for offset in 0..=code_units.len() {
        for inserted in [0, 0xd800, 0xdfff] {
            let mut neighbor = code_units.clone();
            neighbor.insert(offset, inserted);
            neighbors.push(neighbor);
        }
    }
    neighbors
}

// check: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-QUERY-1
#[test]
fn exact_inventory_and_inverse_id_mapping() -> Result<(), &'static str> {
    check(v29::PROFILE == "locked-realm-bootstrap-v29")?;
    let previous = v28::objects();
    let actual = v29::objects();
    let additions = added_names();
    let mut expected: Vec<_> = previous.iter().map(|id| id.name()).collect();
    expected.extend(additions.iter().map(String::as_str));
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));

    check(actual.len() == 246)?;
    check(actual.iter().map(|id| id.name()).eq(expected))?;
    check(actual.iter().copied().collect::<HashSet<_>>().len() == actual.len())?;

    for &old in previous {
        let lifted = Id::from_v28(old);
        check(v28::intrinsic(old.name()) == Some(old))?;
        check(lifted.name() == old.name())?;
        check(lifted.as_v28() == Some(old))?;
        check(v29::intrinsic(old.name()) == Some(lifted))?;
    }
    for &id in actual {
        check(v29::intrinsic(id.name()) == Some(id))?;
        match id.as_v28() {
            Some(old) => {
                check(!additions.iter().any(|name| name == id.name()))?;
                check(Id::from_v28(old) == id)?;
            }
            None => {
                check(additions.iter().any(|name| name == id.name()))?;
                check(v28::intrinsic(id.name()).is_none())?;
            }
        }
    }

    for name in &additions {
        for neighbor in text_neighbors(name) {
            check(v29::intrinsic(&neighbor).is_none())?;
            check(v28::intrinsic(&neighbor).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-QUERY-1
#[test]
fn inherited_object_graph_and_symbols() -> Result<(), &'static str> {
    let old_symbols: &'static [v28::SymbolId] = v29::symbols();
    check(old_symbols.len() == 13 && old_symbols == v28::symbols())?;
    for &symbol in old_symbols {
        check(v29::symbol(symbol.name()) == v28::symbol(symbol.name()))?;
        check(v29::symbol(symbol.name()) == Some(symbol))?;
    }

    for &old in v28::objects() {
        let id = Id::from_v28(old);
        let before = v28::object(old);
        let after: &'static Object = v29::object(id);
        check(after.prototype == before.prototype.map(Id::from_v28))?;
        check(after.call == before.call)?;
        check(after.construct == before.construct)?;
        check(after.extensible == before.extensible)?;
        let slot: Option<v28::ScalarSlot> = v29::scalar_slot(id);
        check(slot == v28::scalar_slot(old))?;

        let inherited: Vec<_> = before.own.iter().map(lift_property).collect();
        if old.name() == "Reflect" {
            let retained = after.own.iter().filter(|row| {
                !REFLECT_METHODS
                    .iter()
                    .any(|(name, _, added)| *added && row.key == Key::String(name))
            });
            check(retained.eq(&inherited))?;
        } else {
            check(after.own == inherited.as_slice())?;
        }
        for (&old_row, expected) in before.own.iter().zip(inherited) {
            match expected.key {
                Key::String(name) => {
                    let key = units(name);
                    check(v29::own_string(id, &key) == Some(&expected))?;
                    check(v28::own_string(old, &key) == Some(&old_row))?;
                }
                Key::Symbol(symbol) => {
                    check(v29::own_symbol(id, symbol) == Some(&expected))?;
                    check(v28::own_symbol(old, symbol) == Some(&old_row))?;
                }
            }
        }
        check(v29::object(id) == after)?;
    }
    Ok(())
}

// check: INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-QUERY-1
#[test]
fn proxy_constructor_and_revocable_descriptors() -> Result<(), &'static str> {
    let proxy = required_id("Proxy")?;
    let revocable = required_id("Proxy.revocable")?;
    let constructor = v29::object(proxy);
    check(proxy != revocable)?;
    check(constructor.prototype == Some(required_id("Function.prototype")?))?;
    check(constructor.call == Dispatch::ThrowTypeError)?;
    check(constructor.construct == Dispatch::Native)?;
    check(!constructor.extensible)?;
    check(v29::scalar_slot(proxy).is_none())?;
    let [length, name] = function_own("Proxy", 2);
    let revocable_edge = locked_data(Key::String("revocable"), Value::Object(revocable));
    check(constructor.own == [length, name, revocable_edge].as_slice())?;
    check_method(revocable, "revocable", 2)?;
    let prototype = units("prototype");
    check(v29::own_string(proxy, &prototype).is_none())?;
    check(v29::own_string(revocable, &prototype).is_none())?;
    check(v29::own_string(proxy, &units("revocable")) == Some(&revocable_edge))
}

// check: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-REFLECT-1, INTRINSIC-PROXY-QUERY-1
#[test]
fn reflect_methods_in_order_with_symbol_tag() -> Result<(), &'static str> {
    let reflect_old = required_old_id("Reflect")?;
    let reflect_id = required_id("Reflect")?;
    check(reflect_id == Id::from_v28(reflect_old))?;
    let reflect = v29::object(reflect_id);
    check(reflect.prototype == Some(required_id("Object.prototype")?))?;
    check(reflect.call == Dispatch::Absent && reflect.construct == Dispatch::Absent)?;
    check(!reflect.extensible)?;
    check(reflect.own.len() == 14)?;

    let mut method_ids = HashSet::new();
    for (index, (key, length, added)) in REFLECT_METHODS.into_iter().enumerate() {
        let name = format!("Reflect.{key}");
        let id = required_id(&name)?;
        check(method_ids.insert(id))?;
        if added {
            check(id.as_v28().is_none())?;
            check(v28::own_string(reflect_old, &units(key)).is_none())?;
        } else {
            check(id == Id::from_v28(required_old_id(&name)?))?;
        }
        let expected = locked_data(Key::String(key), Value::Object(id));
        check(reflect.own[index] == expected)?;
        check(v29::own_string(reflect_id, &units(key)) == Some(&expected))?;
        check_method(id, key, length)?;
    }

    let old_tag = v28::object(reflect_old)
        .own
        .iter()
        .find_map(|row| match row.key {
            Key::Symbol(symbol) => Some(symbol),
            Key::String(_) => None,
        })
        .ok_or("required v28 Reflect symbol tag is missing")?;
    let expected_tag = locked_data(Key::Symbol(old_tag), Value::String("Reflect"));
    check(reflect.own[13] == expected_tag)?;
    for &symbol in v28::symbols() {
        check(v29::own_symbol(reflect_id, symbol) == (symbol == old_tag).then_some(&expected_tag))?;
    }
    for alias in ["toStringTag", "Symbol.toStringTag", old_tag.name()] {
        check(v29::own_string(reflect_id, &units(alias)).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-PROXY-GLOBALS-1, INTRINSIC-PROXY-QUERY-1
#[test]
fn global_recipes_and_protection() -> Result<(), &'static str> {
    let before = v28::initial_globals();
    let after: &'static [Global] = v29::initial_globals();
    let insertion = before
        .iter()
        .position(|recipe| recipe.name == "RangeError")
        .ok_or("required v28 RangeError recipe is missing")?;
    check(insertion > 0 && before[insertion - 1].name == "Promise")?;
    check(after.len() == 33 && after.len() == before.len() + 1)?;
    let mut expected: Vec<_> = before.iter().map(lift_global).collect();
    expected.insert(
        insertion,
        Global {
            name: "Proxy",
            value: GlobalValue::Static(Value::Object(required_id("Proxy")?)),
            writable: false,
            enumerable: false,
            configurable: false,
        },
    );
    check(after == expected.as_slice())?;
    check(v29::initial_globals() == after)?;

    let names: BTreeSet<_> = expected
        .iter()
        .map(|recipe| recipe.name)
        .chain(v29::objects().iter().map(|id| id.name()))
        .chain(REFLECT_METHODS.iter().map(|(key, _, _)| *key))
        .collect();
    let proxy = units("Proxy");
    check(!v28::is_protected(&proxy))?;
    for name in names {
        for input in std::iter::once(units(name)).chain(unit_neighbors(name)) {
            check(v29::is_protected(&input) == (input == proxy || v28::is_protected(&input)))?;
        }
    }
    for input in [vec![], vec![0], vec![0xd800], vec![0xdc00], vec![0xfeff]] {
        check(v29::is_protected(&input) == v28::is_protected(&input))?;
    }
    Ok(())
}

// check: INTRINSIC-PROXY-QUERY-1
#[test]
fn descriptor_queries_respect_owner_and_complete_utf16_key() -> Result<(), &'static str> {
    let mut probes = BTreeSet::new();
    for name in REFLECT_METHODS.iter().map(|(key, _, _)| *key).chain([
        "revocable",
        "length",
        "name",
        "prototype",
        "toStringTag",
    ]) {
        probes.insert(units(name));
        probes.extend(unit_neighbors(name));
    }
    probes.extend([vec![], vec![0], vec![0xd800], vec![0xdc00], vec![0xfeff]]);
    let reflect = required_id("Reflect")?;
    for &id in v29::objects() {
        let rows = v29::object(id).own;
        for key in &probes {
            let expected = rows.iter().find(|row| match row.key {
                Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
                Key::Symbol(_) => false,
            });
            let actual: Option<&'static OwnProperty> = v29::own_string(id, key);
            check(actual == expected)?;
            check(v29::own_string(id, key) == actual)?;
            if let Some(old) = id.as_v28() {
                let added_to_reflect = id == reflect
                    && REFLECT_METHODS.iter().any(|(name, _, added)| {
                        *added && name.encode_utf16().eq(key.iter().copied())
                    });
                if !added_to_reflect {
                    check(actual.copied() == v28::own_string(old, key).map(lift_property))?;
                }
            }
        }
        for &symbol in v28::symbols() {
            let expected = rows.iter().find(|row| row.key == Key::Symbol(symbol));
            check(v29::own_symbol(id, symbol) == expected)?;
            if let Some(old) = id.as_v28() {
                check(expected.copied() == v28::own_symbol(old, symbol).map(lift_property))?;
            }
        }
    }
    Ok(())
}
