#![forbid(unsafe_code)]

use manifest::{Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value};
use pigiron_intrinsic_manifest_v28 as before;
use pigiron_intrinsic_manifest_v29 as manifest;
use std::collections::HashSet;

type Verdict = Result<(), &'static str>;
const ASSERTION: &str = "specgraph assertion";
const OBJECT_ADDITIONS: [(&str, u8); 3] = [("assign", 2), ("isSealed", 1), ("seal", 1)];
const OBJECT_KEYS: [&str; 20] = [
    "length",
    "name",
    "prototype",
    "assign",
    "create",
    "defineProperties",
    "defineProperty",
    "freeze",
    "getOwnPropertyDescriptor",
    "getOwnPropertyDescriptors",
    "getOwnPropertyNames",
    "getOwnPropertySymbols",
    "getPrototypeOf",
    "isExtensible",
    "isFrozen",
    "isSealed",
    "keys",
    "preventExtensions",
    "seal",
    "setPrototypeOf",
];

// Extracted from the Reflect requirement's table in the reviewed node.
const REFLECT: [(&str, u8, bool); 13] = [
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

fn require(condition: bool) -> Verdict {
    if condition { Ok(()) } else { Err(ASSERTION) }
}

fn id(name: &str) -> Result<Id, &'static str> {
    manifest::intrinsic(name).ok_or(ASSERTION)
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn additions() -> impl Iterator<Item = String> {
    ["Proxy".to_owned(), "Proxy.revocable".to_owned()]
        .into_iter()
        .chain(OBJECT_ADDITIONS.map(|(key, _)| format!("Object.{key}")))
        .chain(
            REFLECT
                .into_iter()
                .filter(|&(_, _, new)| new)
                .map(|(key, _, _)| format!("Reflect.{key}")),
        )
}

fn lift_value(value: before::Value) -> Value {
    match value {
        before::Value::Undefined => Value::Undefined,
        before::Value::NumberBits(bits) => Value::NumberBits(bits),
        before::Value::String(text) => Value::String(text),
        before::Value::Object(intrinsic) => Value::Object(Id::from_v28(intrinsic)),
        before::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_row(row: &before::OwnProperty) -> OwnProperty {
    let property = match row.property {
        before::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        before::Property::Accessor { get, set } => Property::Accessor {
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

fn locked(key: &'static str, value: Value) -> OwnProperty {
    OwnProperty {
        key: Key::String(key),
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    }
}

fn metadata(length: u8, name: &'static str) -> [OwnProperty; 2] {
    [
        locked("length", Value::NumberBits(f64::from(length).to_bits())),
        locked("name", Value::String(name)),
    ]
}

fn roles(intrinsic: Id, call: Dispatch, construct: Dispatch) -> Verdict {
    let object = manifest::object(intrinsic);
    require(
        object.prototype == Some(id("Function.prototype")?)
            && object.call == call
            && object.construct == construct
            && !object.extensible
            && manifest::scalar_slot(intrinsic).is_none(),
    )
}

fn native_method(method: Id, length: u8, name: &'static str) -> Verdict {
    roles(method, Dispatch::Native, Dispatch::Absent)?;
    require(manifest::object(method).own == metadata(length, name))
}

// check: INTRINSIC-PROXY-ID-1
#[test]
fn exact_inventory() -> Result<(), &'static str> {
    let added: Vec<_> = additions().collect();
    require(added.iter().collect::<HashSet<_>>().len() == 15)?;
    let mut expected: Vec<_> = before::objects().iter().map(|old| old.name()).collect();
    expected.extend(added.iter().map(String::as_str));
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let ids = manifest::objects();
    require(ids.len() == 249 && ids.iter().map(|id| id.name()).eq(expected))?;
    let mut seen = HashSet::new();
    for &old in before::objects() {
        let lifted = Id::from_v28(old);
        require(seen.insert(lifted) && lifted.as_v28() == Some(old) && lifted == id(old.name())?)?;
    }
    for name in added {
        let new = id(&name)?;
        require(new.name() == name && seen.insert(new) && new.as_v28().is_none())?;
        require(before::intrinsic(&name).is_none())?;
    }
    require(ids.iter().copied().collect::<HashSet<_>>() == seen)
}

// check: INTRINSIC-PROXY-LIFT-1
#[test]
fn inherited_graph() -> Result<(), &'static str> {
    for &old in before::objects() {
        let expected = before::object(old);
        let lifted = Id::from_v28(old);
        let actual = manifest::object(lifted);
        require(
            actual.prototype == expected.prototype.map(Id::from_v28)
                && actual.call == expected.call
                && actual.construct == expected.construct
                && actual.extensible == expected.extensible
                && manifest::scalar_slot(lifted) == before::scalar_slot(old),
        )?;
        let added_keys: Vec<_> = match old.name() {
            "Object" => OBJECT_ADDITIONS.iter().map(|&(key, _)| key).collect(),
            "Reflect" => REFLECT
                .iter()
                .filter_map(|&(key, _, new)| new.then_some(key))
                .collect(),
            _ => Vec::new(),
        };
        require(
            actual
                .own
                .iter()
                .copied()
                .filter(|row| !matches!(row.key, Key::String(key) if added_keys.contains(&key)))
                .eq(expected.own.iter().map(lift_row)),
        )?;
    }
    require(manifest::symbols().len() == 13 && manifest::symbols() == before::symbols())?;
    for &symbol in before::symbols() {
        require(manifest::symbol(symbol.name()) == Some(symbol))?;
    }
    Ok(())
}

// check: INTRINSIC-PROXY-OBJECT-1
#[test]
fn object_constructor_extensions() -> Result<(), &'static str> {
    let constructor = id("Object")?;
    let rows = manifest::object(constructor).own;
    require(
        rows.iter()
            .map(|row| row.key)
            .eq(OBJECT_KEYS.map(Key::String)),
    )?;
    for (key, length) in OBJECT_ADDITIONS {
        let method = id(&format!("Object.{key}"))?;
        require(
            rows.iter().find(|row| row.key == Key::String(key))
                == Some(&locked(key, Value::Object(method))),
        )?;
        native_method(method, length, key)?;
        require(manifest::own_string(method, &utf16("prototype")).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-PROXY-SHAPE-1
#[test]
fn proxy_constructor_and_revocable() -> Result<(), &'static str> {
    let constructor = id("Proxy")?;
    let revocable = id("Proxy.revocable")?;
    require(constructor != revocable)?;
    roles(constructor, Dispatch::ThrowTypeError, Dispatch::Native)?;
    let [length, name] = metadata(2, "Proxy");
    require(
        manifest::object(constructor).own
            == [length, name, locked("revocable", Value::Object(revocable))],
    )?;
    native_method(revocable, 2, "revocable")?;
    for owner in [constructor, revocable] {
        require(manifest::own_string(owner, &utf16("prototype")).is_none())?;
    }
    for (key, length, _) in REFLECT.into_iter().filter(|&(_, _, new)| new) {
        native_method(id(&format!("Reflect.{key}"))?, length, key)?;
    }
    Ok(())
}

// check: INTRINSIC-PROXY-REFLECT-1
#[test]
fn reflect_order_and_methods() -> Result<(), &'static str> {
    let reflect = id("Reflect")?;
    let object = manifest::object(reflect);
    require(
        object.prototype == Some(id("Object.prototype")?)
            && object.call == Dispatch::Absent
            && object.construct == Dispatch::Absent,
    )?;
    let mut expected = Vec::new();
    let mut seen = HashSet::new();
    for (key, length, _) in REFLECT {
        let method = id(&format!("Reflect.{key}"))?;
        require(seen.insert(method))?;
        expected.push(locked(key, Value::Object(method)));
        let method_object = manifest::object(method);
        require(
            method_object.call == Dispatch::Native && method_object.construct == Dispatch::Absent,
        )?;
        for expected_row in metadata(length, key) {
            require(method_object.own.contains(&expected_row))?;
        }
    }
    let symbol = before::symbols()
        .iter()
        .copied()
        .find(|&symbol| {
            before::intrinsic("Reflect")
                .and_then(|old| before::own_symbol(old, symbol))
                .is_some_and(|row| {
                    row.property
                        == before::Property::Data {
                            value: before::Value::String("Reflect"),
                            writable: false,
                        }
                })
        })
        .ok_or("predecessor lacks the Reflect tag vector")?;
    expected.push(OwnProperty {
        key: Key::Symbol(symbol),
        ..locked("", Value::String("Reflect"))
    });
    require(object.own == expected)?;
    require(manifest::own_symbol(reflect, symbol) == expected.last())?;
    require(manifest::own_string(reflect, &utf16(symbol.name())).is_none())?;
    require(manifest::own_string(reflect, &utf16("toStringTag")).is_none())
}

// check: INTRINSIC-PROXY-GLOBALS-1
#[test]
fn exact_global_recipe_delta() -> Result<(), &'static str> {
    let mut expected = Vec::new();
    for old in before::initial_globals() {
        if old.name == "RangeError" {
            require(
                expected
                    .last()
                    .is_some_and(|row: &Global| row.name == "Promise"),
            )?;
            expected.push(Global {
                name: "Proxy",
                value: GlobalValue::Static(Value::Object(id("Proxy")?)),
                writable: false,
                enumerable: false,
                configurable: false,
            });
        }
        let value = match old.value {
            before::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            before::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            before::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        expected.push(Global {
            name: old.name,
            value,
            writable: old.writable,
            enumerable: old.enumerable,
            configurable: old.configurable,
        });
    }
    let actual = manifest::initial_globals();
    require(actual.len() == 33 && actual == expected)?;
    for row in actual {
        let units = utf16(row.name);
        require(
            manifest::is_protected(&units) == (row.name == "Proxy" || before::is_protected(&units)),
        )?;
    }
    for name in [
        "Proxy.revocable",
        "proxy",
        "Prox",
        "Proxy\0",
        "\u{feff}Proxy",
        "Proxyx",
        "",
    ] {
        let units = utf16(name);
        require(manifest::is_protected(&units) == before::is_protected(&units))?;
    }
    Ok(())
}

fn modeled_own(owner: Id, units: &[u16]) -> Option<&'static OwnProperty> {
    manifest::object(owner).own.iter().find(
        |row| matches!(row.key, Key::String(key) if key.encode_utf16().eq(units.iter().copied())),
    )
}

fn name_near_misses(name: &str) -> [String; 6] {
    [
        format!("{name}\0"),
        format!("{name}x"),
        format!("x{name}"),
        format!("\u{feff}{name}"),
        name[..name.len() - 1].to_owned(),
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

// check: INTRINSIC-PROXY-QUERY-1
#[test]
fn exhaustive_lookup_and_near_misses() -> Result<(), &'static str> {
    require(manifest::PROFILE == "locked-realm-bootstrap-v29")?;
    for &owner in manifest::objects() {
        require(manifest::intrinsic(owner.name()) == Some(owner))?;
        let object = manifest::object(owner);
        require(manifest::object(owner) == object)?;
        for row in object.own {
            let actual = match row.key {
                Key::String(key) => manifest::own_string(owner, &utf16(key)),
                Key::Symbol(symbol) => manifest::own_symbol(owner, symbol),
            };
            require(actual == Some(row))?;
        }
        for &symbol in before::symbols() {
            let expected = object.own.iter().find(|row| row.key == Key::Symbol(symbol));
            require(manifest::own_symbol(owner, symbol) == expected)?;
        }
        for (key, _, _) in REFLECT {
            let units = utf16(key);
            require(manifest::own_string(owner, &units) == modeled_own(owner, &units))?;
        }
        for key in [
            "revocable",
            "assign",
            "isSealed",
            "seal",
            "prototype",
            "length",
            "name",
        ] {
            let units = utf16(key);
            require(manifest::own_string(owner, &units) == modeled_own(owner, &units))?;
        }
    }
    for name in additions() {
        for near in name_near_misses(&name) {
            require(manifest::intrinsic(&near) == before::intrinsic(&near).map(Id::from_v28))?;
        }
        let (owner, key) = name.rsplit_once('.').unwrap_or(("Proxy", "revocable"));
        let owner = id(owner)?;
        for near in name_near_misses(key) {
            let units = utf16(&near);
            require(manifest::own_string(owner, &units) == modeled_own(owner, &units))?;
        }
        let mut near = utf16(key);
        near.insert(near.len() / 2, 0xd800);
        require(manifest::own_string(owner, &near).is_none())?;
        let middle = near.len() / 2;
        near[middle] = 0;
        require(manifest::own_string(owner, &near).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-PROXY-QUERY-1, INTRINSIC-PROXY-GLOBALS-1
#[test]
fn randomized_utf16_inputs() -> Result<(), &'static str> {
    let mut state = 0x91f3_2ab7_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let ids = manifest::objects();
    require(!ids.is_empty())?;
    for _ in 0..1024 {
        let owner = ids[next() as usize % ids.len()];
        let rows = manifest::object(owner).own;
        let mut units = match rows
            .get(next() as usize % rows.len().max(1))
            .map(|row| row.key)
        {
            Some(Key::String(key)) => utf16(key),
            _ => utf16("Proxy"),
        };
        match next() % 4 {
            0 => {}
            1 => units.insert(next() as usize % (units.len() + 1), next() as u16),
            2 => {
                units.pop();
            }
            _ => units = (0..next() % 12).map(|_| next() as u16).collect(),
        }
        require(manifest::own_string(owner, &units) == modeled_own(owner, &units))?;
        require(
            manifest::is_protected(&units)
                == (units == utf16("Proxy") || before::is_protected(&units)),
        )?;
    }
    Ok(())
}
