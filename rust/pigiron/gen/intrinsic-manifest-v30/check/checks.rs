#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

use current::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};

// Generated vector inputs.
const METHODS: [(&str, &str); 2] = [("Object.entries", "entries"), ("Object.values", "values")];
const OBJECT_KEYS: [&str; 22] = [
    "length",
    "name",
    "prototype",
    "assign",
    "create",
    "defineProperties",
    "defineProperty",
    "entries",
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
    "values",
];
const CANONICAL_LOOKUPS: [&str; 3] = ["Object.entries", "Object.values", "Object.keys"];
const ARRAY_METHODS: [&str; 2] = ["Array.prototype.entries", "Array.prototype.values"];
const INTRINSIC_MISSES: [&str; 7] = [
    "object.entries",
    "Object.Entries",
    "Object.valu",
    "Object.values\0",
    "Object.entries\u{feff}",
    " Object.values",
    "Map\0",
];
const UTF16_MISSES: [&str; 6] = [
    "Entries",
    "entrie",
    "entries\0",
    "values ",
    "\u{feff}values",
    "Object.entries",
];
const UNPAIRED_PREFIX: &str = "values";
const UNPAIRED_UNIT: u16 = 0xd800;
const OWNER_MISSES: [&str; 3] = ["Object.prototype", "Proxy", "Reflect"];
const METHOD_MISSES: [&str; 2] = ["prototype", "call"];
const REFLECT_STRING_MISSES: [&str; 2] = ["Symbol.toStringTag", "toStringTag"];
const UNPROTECTED_NAMES: [&str; 8] = [
    "Object.entries",
    "Object.values",
    "entries",
    "values",
    "proxy",
    "Proxy\0",
    "\u{feff}Proxy",
    "A",
];
// END VECTOR INPUTS

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn frozen(key: &'static str, value: Value) -> OwnProperty {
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

// Resolve expected edges by predecessor name, independently of both conversions.
fn resolve(id: previous::Id) -> Result<Id, &'static str> {
    current::intrinsic(id.name()).ok_or("specgraph assertion")
}

fn expected_value(value: previous::Value) -> Result<Value, &'static str> {
    Ok(match value {
        previous::Value::Undefined => Value::Undefined,
        previous::Value::NumberBits(bits) => Value::NumberBits(bits),
        previous::Value::String(text) => Value::String(text),
        previous::Value::Object(id) => Value::Object(resolve(id)?),
        previous::Value::Symbol(id) => Value::Symbol(id),
    })
}

fn expected_row(row: &previous::OwnProperty) -> Result<OwnProperty, &'static str> {
    let property = match row.property {
        previous::Property::Data { value, writable } => Property::Data {
            value: expected_value(value)?,
            writable,
        },
        previous::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(resolve).transpose()?,
            set: set.map(resolve).transpose()?,
        },
    };
    Ok(OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    })
}

// check: INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1
#[test]
fn compare_inventories_and_inverses() -> Result<(), &'static str> {
    let mut expected: Vec<_> = previous::objects().iter().map(|id| id.name()).collect();
    expected.extend(METHODS.map(|(name, _)| name));
    expected.sort_unstable();
    let ids = current::objects();
    let names: Vec<_> = ids.iter().map(|id| id.name()).collect();
    verdict(current::PROFILE == "locked-realm-bootstrap-v30" && ids.len() == 251)?;
    verdict(names == expected && names.windows(2).all(|pair| pair[0] < pair[1]))?;
    for &id in ids {
        verdict(current::intrinsic(id.name()) == Some(id))?;
        verdict(id.as_v29() == previous::intrinsic(id.name()))?;
    }
    for &id in previous::objects() {
        let lifted = Id::from_v29(id);
        verdict(lifted.name() == id.name() && lifted == resolve(id)?)?;
        verdict(lifted.as_v29() == Some(id))?;
    }
    for (name, _) in METHODS {
        verdict(previous::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1
#[test]
fn canonical_intrinsic_lookup() -> Result<(), &'static str> {
    let [entries, values, keys] = CANONICAL_LOOKUPS.map(current::intrinsic);
    verdict(entries.is_some() && values.is_some() && keys.is_some())?;
    verdict(entries != values && entries != keys && values != keys)?;
    verdict(keys.and_then(Id::as_v29) == previous::intrinsic("Object.keys"))
}

// check: INTRINSIC-OBJENUM-LIFT-1, INTRINSIC-OBJENUM-GRAPH-1
#[test]
fn array_aliases() -> Result<(), &'static str> {
    let [entries, values] = ARRAY_METHODS.map(current::intrinsic);
    for ((qualified, _), (name, array_id)) in METHODS
        .into_iter()
        .zip(ARRAY_METHODS.into_iter().zip([entries, values]))
    {
        verdict(array_id.is_some() && array_id != current::intrinsic(qualified))?;
        verdict(array_id.and_then(Id::as_v29) == previous::intrinsic(name))?;
    }
    let array = current::intrinsic("Array.prototype").ok_or("specgraph assertion")?;
    let iterator = current::symbol("iterator").ok_or("specgraph assertion")?;
    let values = values.ok_or("specgraph assertion")?;
    verdict(matches!(current::own_symbol(array, iterator), Some(row)
        if matches!(row.property, Property::Data { value: Value::Object(id), .. } if id == values)))
}

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn exact_intrinsic_misses() -> Result<(), &'static str> {
    for name in INTRINSIC_MISSES {
        verdict(current::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-GRAPH-1
#[test]
fn compare_retained_graph() -> Result<(), &'static str> {
    for &id in previous::objects() {
        let old = previous::object(id);
        let lifted = resolve(id)?;
        let new = current::object(lifted);
        verdict(new.prototype.map(Id::name) == old.prototype.map(previous::Id::name))?;
        verdict(new.prototype == old.prototype.map(resolve).transpose()?)?;
        verdict(
            (
                new.call,
                new.construct,
                new.extensible,
                current::scalar_slot(lifted),
            ) == (
                old.call,
                old.construct,
                old.extensible,
                previous::scalar_slot(id),
            ),
        )?;
        let expected = old
            .own
            .iter()
            .map(expected_row)
            .collect::<Result<Vec<_>, _>>()?;
        let retained = new.own.iter().copied().filter(|row| {
            id.name() != "Object" || !METHODS.iter().any(|(_, key)| row.key == Key::String(key))
        });
        verdict(retained.eq(expected))?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-OBJECT-1
#[test]
fn compare_object_own_rows() -> Result<(), &'static str> {
    let id = current::intrinsic("Object").ok_or("specgraph assertion")?;
    let own = current::object(id).own;
    verdict(
        own.iter()
            .map(|row| row.key)
            .eq(OBJECT_KEYS.map(Key::String)),
    )?;
    for (index, (qualified, key)) in [7, 21].into_iter().zip(METHODS) {
        let method = current::intrinsic(qualified).ok_or("specgraph assertion")?;
        verdict(own.get(index) == Some(&frozen(key, Value::Object(method))))?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-METHOD-1
#[test]
fn compare_method_records() -> Result<(), &'static str> {
    let parent = current::intrinsic("Function.prototype").ok_or("specgraph assertion")?;
    for (qualified, key) in METHODS {
        let id = current::intrinsic(qualified).ok_or("specgraph assertion")?;
        let method = current::object(id);
        verdict(
            method.prototype == Some(parent)
                && method.call == Dispatch::Native
                && method.construct == Dispatch::Absent
                && !method.extensible
                && current::scalar_slot(id).is_none(),
        )?;
        verdict(
            method.own
                == [
                    frozen("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
                    frozen("name", Value::String(key)),
                ],
        )?;
    }
    Ok(())
}

fn utf16(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

fn own_string(id: Id, key: &str) -> Option<&'static OwnProperty> {
    current::own_string(id, &utf16(key))
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn exact_utf16_queries() -> Result<(), &'static str> {
    let owner = current::intrinsic("Object").ok_or("specgraph assertion")?;
    for (qualified, key) in METHODS {
        let method = current::intrinsic(qualified).ok_or("specgraph assertion")?;
        verdict(own_string(owner, key) == Some(&frozen(key, Value::Object(method))))?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn exact_utf16_misses() -> Result<(), &'static str> {
    let owner = current::intrinsic("Object").ok_or("specgraph assertion")?;
    for key in UTF16_MISSES {
        verdict(own_string(owner, key).is_none())?;
    }
    let mut unpaired = utf16(UNPAIRED_PREFIX);
    unpaired.push(UNPAIRED_UNIT);
    verdict(current::own_string(owner, &unpaired).is_none())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn owner_boundaries() -> Result<(), &'static str> {
    for name in OWNER_MISSES {
        let owner = current::intrinsic(name).ok_or("specgraph assertion")?;
        for (_, key) in METHODS {
            verdict(own_string(owner, key).is_none())?;
        }
    }
    for (name, _) in METHODS {
        let method = current::intrinsic(name).ok_or("specgraph assertion")?;
        for key in METHOD_MISSES {
            verdict(own_string(method, key).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn symbol_boundary() -> Result<(), &'static str> {
    for name in ["Object", METHODS[0].0, METHODS[1].0] {
        let owner = current::intrinsic(name).ok_or("specgraph assertion")?;
        for &symbol in previous::symbols() {
            verdict(current::own_symbol(owner, symbol).is_none())?;
        }
    }
    let reflect = current::intrinsic("Reflect").ok_or("specgraph assertion")?;
    let tag = current::symbol("toStringTag").ok_or("specgraph assertion")?;
    verdict(matches!(current::own_symbol(reflect, tag), Some(row)
        if matches!(row.property, Property::Data { value: Value::String("Reflect"), .. })))
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn string_and_symbol_separation() -> Result<(), &'static str> {
    let reflect = current::intrinsic("Reflect").ok_or("specgraph assertion")?;
    for key in REFLECT_STRING_MISSES {
        verdict(own_string(reflect, key).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-GLOBALS-1
#[test]
fn global_recipe_comparison() -> Result<(), &'static str> {
    let old = previous::initial_globals();
    let new = current::initial_globals();
    verdict(new.len() == 33 && old.len() == new.len())?;
    for (old, new) in old.iter().zip(new) {
        let expected = match old.value {
            previous::GlobalValue::Static(value) => GlobalValue::Static(expected_value(value)?),
            previous::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            previous::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        verdict(
            (
                new.name,
                new.value,
                new.writable,
                new.enumerable,
                new.configurable,
            ) == (
                old.name,
                expected,
                old.writable,
                old.enumerable,
                old.configurable,
            ),
        )?;
    }
    let object = current::intrinsic("Object").ok_or("specgraph assertion")?;
    for (name, value) in [
        ("Object", GlobalValue::Static(Value::Object(object))),
        ("globalThis", GlobalValue::CompartmentGlobal),
        ("Compartment", GlobalValue::CompartmentConstructor),
    ] {
        verdict(
            new.iter()
                .any(|recipe| recipe.name == name && recipe.value == value),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protected_names() -> Result<(), &'static str> {
    for recipe in previous::initial_globals() {
        let units = utf16(recipe.name);
        verdict(current::is_protected(&units) == previous::is_protected(&units))?;
    }
    verdict(current::is_protected(&utf16("Proxy")))?;
    for name in UNPROTECTED_NAMES {
        let units = utf16(name);
        verdict(!current::is_protected(&units) && !previous::is_protected(&units))?;
    }
    for unit in 0..=u16::MAX {
        verdict(current::is_protected(&[unit]) == previous::is_protected(&[unit]))?;
    }
    Ok(())
}

fn draw(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn find_string<'a>(rows: &'a [OwnProperty], input: &[u16]) -> Option<&'a OwnProperty> {
    rows.iter().find(
        |row| matches!(row.key, Key::String(key) if key.encode_utf16().eq(input.iter().copied())),
    )
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn queries_match_independent_descriptor_search() -> Result<(), &'static str> {
    let mut seed = 0x916d_35bc_92b1_0777;
    let ids = current::objects();
    for &id in ids {
        let rows = current::object(id).own;
        for &symbol in previous::symbols() {
            verdict(
                current::own_symbol(id, symbol)
                    == rows.iter().find(|row| row.key == Key::Symbol(symbol)),
            )?;
        }
        for row in rows {
            if let Key::String(key) = row.key {
                let mut units = utf16(key);
                verdict(current::own_string(id, &units) == Some(row))?;
                units.push(draw(&mut seed) as u16);
                verdict(current::own_string(id, &units) == find_string(rows, &units))?;
                units.pop();
                units.pop();
                verdict(current::own_string(id, &units) == find_string(rows, &units))?;
                if let Some(first) = units.first_mut() {
                    *first = draw(&mut seed) as u16;
                }
                verdict(current::own_string(id, &units) == find_string(rows, &units))?;
            }
        }
        for _ in 0..16 {
            let len = (draw(&mut seed) % 12) as usize;
            let input: Vec<_> = (0..len).map(|_| draw(&mut seed) as u16).collect();
            verdict(current::own_string(id, &input) == find_string(rows, &input))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn symbol_inventory_and_exact_lookup() -> Result<(), &'static str> {
    verdict(current::symbols().len() == 13 && current::symbols() == previous::symbols())?;
    for &symbol in previous::symbols() {
        let name = symbol.name();
        verdict(current::symbol(name) == Some(symbol))?;
        for spell in [
            format!("{name}\0"),
            format!(" {name}"),
            name.to_uppercase(),
            format!("{name}\u{feff}"),
            String::new(),
        ] {
            verdict(current::symbol(&spell) == previous::symbol(&spell))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn generated_lookup_and_protection_spellings() -> Result<(), &'static str> {
    let mut seed = 0x8b9b_77ba_20bc_84c9;
    for id in current::objects() {
        let name = id.name();
        for changed in [
            format!("{name}\0"),
            format!("{name}\u{feff}"),
            name[..name.char_indices().last().map_or(0, |(index, _)| index)].to_owned(),
        ] {
            let expected = current::objects()
                .iter()
                .copied()
                .find(|id| id.name() == changed);
            verdict(current::intrinsic(&changed) == expected)?;
            let units = utf16(&changed);
            verdict(current::is_protected(&units) == previous::is_protected(&units))?;
        }
    }
    for recipe in previous::initial_globals() {
        let mut units = utf16(recipe.name);
        units.push(draw(&mut seed) as u16);
        verdict(current::is_protected(&units) == previous::is_protected(&units))?;
        units.rotate_right(1);
        verdict(current::is_protected(&units) == previous::is_protected(&units))?;
    }
    for _ in 0..1024 {
        let len = (draw(&mut seed) % 20) as usize;
        let units: Vec<_> = (0..len).map(|_| draw(&mut seed) as u16).collect();
        verdict(current::is_protected(&units) == previous::is_protected(&units))?;
    }
    Ok(())
}
