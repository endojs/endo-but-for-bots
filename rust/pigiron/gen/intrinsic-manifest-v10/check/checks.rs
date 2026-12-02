#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v9 as v9;
use pigiron_intrinsic_manifest_v10 as v10;
use v10::{Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, ScalarSlot, Value};

type Check = Result<(), &'static str>;
type ObjectRow = (
    &'static str,
    &'static str,
    Dispatch,
    Dispatch,
    Option<ScalarSlot>,
    &'static [&'static str],
);

// Data extracted from the three Contract tables in intrinsic-manifest-v10.md.
const OBJECT_ROWS: &[ObjectRow] = &[
    (
        "Boolean",
        "Function.prototype",
        Dispatch::Native,
        Dispatch::Native,
        None,
        &["length", "name", "prototype"],
    ),
    (
        "Boolean.prototype",
        "Object.prototype",
        Dispatch::Absent,
        Dispatch::Absent,
        Some(ScalarSlot::BooleanData(false)),
        &["constructor", "toString", "valueOf"],
    ),
    (
        "Number",
        "Function.prototype",
        Dispatch::Native,
        Dispatch::Native,
        None,
        &[
            "length",
            "name",
            "EPSILON",
            "isFinite",
            "isInteger",
            "isNaN",
            "isSafeInteger",
            "MAX_SAFE_INTEGER",
            "MAX_VALUE",
            "MIN_SAFE_INTEGER",
            "MIN_VALUE",
            "NaN",
            "NEGATIVE_INFINITY",
            "POSITIVE_INFINITY",
            "prototype",
        ],
    ),
    (
        "Number.prototype",
        "Object.prototype",
        Dispatch::Absent,
        Dispatch::Absent,
        Some(ScalarSlot::NumberData(0)),
        &["constructor", "toString", "valueOf"],
    ),
];

const METHOD_ROWS: &[(&str, &str, u64)] = &[
    ("Boolean.prototype", "toString", 0),
    ("Boolean.prototype", "valueOf", 0),
    ("Number.prototype", "valueOf", 0),
    ("Number.prototype", "toString", 1),
    ("Number", "isFinite", 1),
    ("Number", "isInteger", 1),
    ("Number", "isNaN", 1),
    ("Number", "isSafeInteger", 1),
];

const CONSTANT_ROWS: &[(&str, u64)] = &[
    ("EPSILON", 0x3cb0000000000000),
    ("MAX_SAFE_INTEGER", 0x433fffffffffffff),
    ("MAX_VALUE", 0x7fefffffffffffff),
    ("MIN_SAFE_INTEGER", 0xc33fffffffffffff),
    ("MIN_VALUE", 0x0000000000000001),
    ("NaN", 0x7ff8000000000000),
    ("NEGATIVE_INFINITY", 0xfff0000000000000),
    ("POSITIVE_INFINITY", 0x7ff0000000000000),
];

fn verdict(satisfied: bool) -> Check {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn required<T>(value: Option<T>) -> Result<T, &'static str> {
    value.ok_or("specgraph assertion")
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn lift_value(value: v9::Value) -> Value {
    match value {
        v9::Value::Undefined => Value::Undefined,
        v9::Value::NumberBits(bits) => Value::NumberBits(bits),
        v9::Value::String(text) => Value::String(text),
        v9::Value::Object(id) => Value::Object(Id::from_v9(id)),
        v9::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(old: &v9::OwnProperty) -> OwnProperty {
    let property = match old.property {
        v9::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v9::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v9),
            set: set.map(Id::from_v9),
        },
    };
    OwnProperty {
        key: old.key,
        enumerable: old.enumerable,
        configurable: old.configurable,
        property,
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

fn new_names() -> Vec<String> {
    OBJECT_ROWS
        .iter()
        .map(|row| row.0.to_owned())
        .chain(
            METHOD_ROWS
                .iter()
                .map(|(owner, name, _)| format!("{owner}.{name}")),
        )
        .collect()
}

// check: INTRINSIC-V10-ID-1
#[test]
fn sorted_identity_union_and_v9_bridge() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v9::objects()
        .iter()
        .map(|id| id.name().to_owned())
        .collect();
    let additions = new_names();
    expected.extend(additions.iter().cloned());
    expected.sort_unstable();
    verdict(v10::PROFILE == "locked-realm-bootstrap-v10")?;
    verdict(
        v10::objects()
            .iter()
            .map(|id| id.name())
            .eq(expected.iter().map(String::as_str)),
    )?;
    for old in v9::objects() {
        let next = Id::from_v9(*old);
        verdict(next.name() == old.name())?;
        verdict(next.as_v9() == Some(*old))?;
        verdict(v10::intrinsic(old.name()) == Some(next))?;
    }
    for &id in v10::objects() {
        verdict(v10::intrinsic(id.name()) == Some(id))?;
        verdict(id.as_v9() == v9::intrinsic(id.name()))?;
        if additions.iter().any(|name| name == id.name()) {
            verdict(id.as_v9().is_none())?;
        }
    }
    Ok(())
}

// The selected mutation and character vary deterministically across all names.
fn next_random(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

// check: INTRINSIC-V10-ID-1
#[test]
fn identity_lookup_requires_exact_bytes() -> Result<(), &'static str> {
    let additions = new_names();
    let mut state = 0x2f91_be31;
    for original in additions
        .iter()
        .map(String::as_str)
        .chain(v9::objects().iter().map(|id| id.name()))
    {
        let positions: Vec<_> = original
            .char_indices()
            .map(|(i, _)| i)
            .chain([original.len()])
            .collect();
        let mut variants = vec![
            original.to_ascii_lowercase(),
            original.to_ascii_uppercase(),
            original[..positions[positions.len() - 2]].to_owned(),
            format!("x{original}"),
            format!("\u{feff}{original}"),
            format!("{original}\0"),
            format!("{original}é"),
        ];
        for _ in 0..8 {
            let mut edited = original.to_owned();
            let position = positions[next_random(&mut state) as usize % positions.len()];
            let byte = b'A' + (next_random(&mut state) % 26) as u8;
            edited.insert(position, char::from(byte));
            variants.push(edited);
        }
        for variant in variants {
            let expected = if additions.contains(&variant) {
                Some(variant.as_str())
            } else {
                v9::intrinsic(&variant).map(|id| id.name())
            };
            verdict(v10::intrinsic(&variant).map(Id::name) == expected)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V10-SHAPE-1
#[test]
fn boxed_objects_have_the_contract_rows() -> Result<(), &'static str> {
    for &(name, prototype, call, construct, slot, keys) in OBJECT_ROWS {
        let id = required(v10::intrinsic(name))?;
        let actual = v10::object(id);
        verdict(actual.prototype == v10::intrinsic(prototype))?;
        verdict(actual.call == call && actual.construct == construct && !actual.extensible)?;
        verdict(v10::scalar_slot(id) == slot)?;
        let mut descriptors = Vec::new();
        for &key in keys {
            let value = match key {
                "length" => Value::NumberBits(1.0f64.to_bits()),
                "name" => Value::String(name),
                "constructor" => {
                    let constructor = name
                        .strip_suffix(".prototype")
                        .ok_or("invalid contract object row")?;
                    Value::Object(required(v10::intrinsic(constructor))?)
                }
                "prototype" => {
                    Value::Object(required(v10::intrinsic(&format!("{name}.prototype")))?)
                }
                _ => match CONSTANT_ROWS.iter().find(|(constant, _)| *constant == key) {
                    Some((_, bits)) => Value::NumberBits(*bits),
                    None => Value::Object(required(v10::intrinsic(&format!("{name}.{key}")))?),
                },
            };
            descriptors.push(frozen(key, value));
        }
        verdict(actual.own == descriptors.as_slice())?;
    }
    Ok(())
}

// check: INTRINSIC-V10-SHAPE-1
#[test]
fn boxed_methods_have_the_contract_rows() -> Result<(), &'static str> {
    let mut identities = Vec::new();
    for &(owner, key, length) in METHOD_ROWS {
        let full_name = format!("{owner}.{key}");
        let id = required(v10::intrinsic(&full_name))?;
        verdict(!identities.contains(&id))?;
        identities.push(id);
        let actual = v10::object(id);
        verdict(actual.prototype == v10::intrinsic("Function.prototype"))?;
        verdict(actual.call == Dispatch::Native && actual.construct == Dispatch::Absent)?;
        verdict(!actual.extensible && v10::scalar_slot(id).is_none())?;
        verdict(
            actual.own
                == [
                    frozen("length", Value::NumberBits((length as f64).to_bits())),
                    frozen("name", Value::String(key)),
                ],
        )?;
    }
    Ok(())
}

// check: INTRINSIC-V10-SHAPE-1
#[test]
fn predecessor_object_rows_lift_without_changes() -> Result<(), &'static str> {
    for &old_id in v9::objects() {
        let old = v9::object(old_id);
        let id = Id::from_v9(old_id);
        let actual = v10::object(id);
        verdict(actual.prototype == old.prototype.map(Id::from_v9))?;
        verdict(actual.call == old.call && actual.construct == old.construct)?;
        verdict(actual.extensible == old.extensible)?;
        verdict(
            actual
                .own
                .iter()
                .copied()
                .eq(old.own.iter().map(lift_property)),
        )?;
        verdict(v10::scalar_slot(id).is_none())?;
    }
    Ok(())
}

fn expected_string(own: &[OwnProperty], query: &[u16]) -> Option<OwnProperty> {
    own.iter().copied().find(|entry| match entry.key {
        Key::String(key) => key.encode_utf16().eq(query.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// check: INTRINSIC-V10-SHAPE-1
#[test]
fn own_lookup_uses_exact_utf16_and_symbol_identity() -> Result<(), &'static str> {
    let mut state = 0x913d_015b;
    for &id in v10::objects() {
        let own = v10::object(id).own;
        for &symbol in v9::symbols() {
            let expected = own.iter().find(|entry| entry.key == Key::Symbol(symbol));
            verdict(v10::own_symbol(id, symbol) == expected)?;
        }
        let mut queries: Vec<_> = [
            "",
            "constructor",
            "toString",
            "valueOf",
            "prototype",
            "call",
            "Symbol.iterator",
            "Symbol.toStringTag",
            "toFixed",
            "toPrecision",
            "toExponential",
            "toLocaleString",
            "parseInt",
            "parseFloat",
            "Boolean",
            "Number",
        ]
        .into_iter()
        .map(utf16)
        .collect();
        for property in own {
            if let Key::String(key) = property.key {
                let exact = utf16(key);
                queries.push(exact.clone());
                queries.push(utf16(&key.to_ascii_uppercase()));
                queries.push(utf16(&format!("\u{feff}{key}")));
                queries.push(utf16(&format!("{key}\0")));
                let mut malformed = exact;
                malformed.push(0xd800);
                queries.push(malformed);
            }
        }
        for _ in 0..12 {
            let index = next_random(&mut state) as usize % queries.len();
            let mut query = queries[index].clone();
            let position = next_random(&mut state) as usize % (query.len() + 1);
            query.insert(position, next_random(&mut state) as u16);
            queries.push(query);
        }
        for query in queries {
            verdict(v10::own_string(id, &query).copied() == expected_string(own, &query))?;
        }
    }
    Ok(())
}

fn lift_global(old: &v9::Global) -> Global {
    let value = match old.value {
        v9::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v9::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v9::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: old.name,
        value,
        writable: old.writable,
        enumerable: old.enumerable,
        configurable: old.configurable,
    }
}

// check: INTRINSIC-V10-GLOBALS-1
#[test]
fn globals_preserve_recipes_and_canonical_constructor_aliases() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v9::initial_globals().iter().map(lift_global).collect();
    for (name, before) in [("Boolean", "Compartment"), ("Number", "Object")] {
        let id = required(v10::intrinsic(name))?;
        let index = expected
            .iter()
            .position(|recipe| recipe.name == before)
            .ok_or("missing predecessor insertion anchor")?;
        expected.insert(
            index,
            Global {
                name,
                value: GlobalValue::Static(Value::Object(id)),
                writable: false,
                enumerable: false,
                configurable: false,
            },
        );
    }
    let number = expected
        .iter()
        .position(|recipe| recipe.name == "Number")
        .ok_or("missing Number recipe in reference model")?;
    verdict(number > 0 && expected[number - 1].name == "Math")?;
    verdict(v10::initial_globals() == expected.as_slice())
}

fn expected_protected(name: &[u16]) -> bool {
    ["Boolean", "Number"]
        .iter()
        .any(|key| key.encode_utf16().eq(name.iter().copied()))
        || v9::is_protected(name)
}

// check: INTRINSIC-V10-GLOBALS-1
#[test]
fn protected_lookup_adds_only_exact_constructor_names() -> Result<(), &'static str> {
    let mut state = 0x2c51_539b;
    let candidates = v9::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(v9::objects().iter().map(|id| id.name()))
        .chain([
            "Boolean",
            "Number",
            "Boolean.prototype",
            "Number.prototype",
            "",
        ]);
    for name in candidates {
        let exact = utf16(name);
        let mut queries = vec![
            exact.clone(),
            utf16(&name.to_ascii_lowercase()),
            utf16(&name.to_ascii_uppercase()),
            utf16(&format!("\u{feff}{name}")),
            utf16(&format!("{name}é")),
            utf16(&format!("{name}\0")),
        ];
        for end in 0..exact.len() {
            queries.push(exact[..end].to_vec());
        }
        let mut malformed = exact.clone();
        malformed.push(0xdfff);
        queries.push(malformed);
        for _ in 0..8 {
            let mut query = exact.clone();
            let at = next_random(&mut state) as usize % (query.len() + 1);
            query.insert(at, next_random(&mut state) as u16);
            queries.push(query);
        }
        for query in queries {
            verdict(v10::is_protected(&query) == expected_protected(&query))?;
        }
    }
    Ok(())
}

fn check_id_edge(id: Id) -> Check {
    verdict(v10::objects().contains(&id) && v10::intrinsic(id.name()) == Some(id))
}

fn check_value_edge(value: Value) -> Check {
    match value {
        Value::Object(id) => check_id_edge(id),
        Value::Symbol(id) => {
            verdict(v10::symbols().contains(&id) && v10::symbol(id.name()) == Some(id))
        }
        _ => Ok(()),
    }
}

// check: INTRINSIC-V10-GLOBALS-1
#[test]
fn symbols_and_all_metadata_edges_resolve() -> Result<(), &'static str> {
    verdict(v10::symbols() == v9::symbols())?;
    for &symbol in v9::symbols() {
        let name = symbol.name();
        verdict(v10::symbol(name) == Some(symbol))?;
        for variant in [
            name.to_ascii_lowercase(),
            name.to_ascii_uppercase(),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            format!("{name}é"),
            format!("x{name}"),
        ] {
            verdict(v10::symbol(&variant) == v9::symbol(&variant))?;
        }
    }
    for &id in v10::objects() {
        let object = v10::object(id);
        if let Some(prototype) = object.prototype {
            check_id_edge(prototype)?;
        }
        for entry in object.own {
            if let Key::Symbol(symbol) = entry.key {
                check_value_edge(Value::Symbol(symbol))?;
            }
            match entry.property {
                Property::Data { value, .. } => check_value_edge(value)?,
                Property::Accessor { get, set } => {
                    for id in [get, set].into_iter().flatten() {
                        check_id_edge(id)?;
                    }
                }
            }
        }
    }
    for recipe in v10::initial_globals() {
        if let GlobalValue::Static(value) = recipe.value {
            check_value_edge(value)?;
        }
    }
    Ok(())
}
