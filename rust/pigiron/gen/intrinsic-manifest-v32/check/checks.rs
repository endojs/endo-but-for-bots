#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v31 as v31;
use pigiron_intrinsic_manifest_v32 as v32;
use v32::{Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value};

const ADDITIONS: [(&str, u64); 4] = [
    ("isFinite", 0x3ff0_0000_0000_0000),
    ("isNaN", 0x3ff0_0000_0000_0000),
    ("parseFloat", 0x3ff0_0000_0000_0000),
    ("parseInt", 0x4000_0000_0000_0000),
];

fn verdict(condition: bool) -> Result<(), &'static str> {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<Id, &'static str> {
    v32::intrinsic(name).ok_or("specgraph assertion")
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn lift_value(value: v31::Value) -> Value {
    match value {
        v31::Value::Undefined => Value::Undefined,
        v31::Value::NumberBits(bits) => Value::NumberBits(bits),
        v31::Value::String(string) => Value::String(string),
        v31::Value::Object(old) => Value::Object(Id::from_v31(old)),
        v31::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_own(own: &v31::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v31::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v31::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v31),
            set: set.map(Id::from_v31),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

fn frozen_row(name: &'static str, value: Value) -> OwnProperty {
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

fn frozen_recipe(name: &'static str, id: Id) -> Global {
    Global {
        name,
        value: GlobalValue::Static(Value::Object(id)),
        writable: false,
        enumerable: false,
        configurable: false,
    }
}

// check: INTRINSIC-NUMGLOBAL-IDS-1
#[test]
fn object_inventory_and_projections() -> Result<(), &'static str> {
    verdict(v32::PROFILE == "locked-realm-bootstrap-v32")?;
    let mut expected: Vec<_> = v31::objects().iter().map(|id| id.name()).collect();
    verdict(expected.len() == 254)?;
    expected.extend(ADDITIONS.map(|(name, _)| name));
    expected.sort_unstable_by_key(|name| name.as_bytes());
    let names: Vec<_> = v32::objects().iter().map(|id| id.name()).collect();
    verdict(names.len() == 258 && names == expected)?;
    for &old in v31::objects() {
        let lifted = Id::from_v31(old);
        verdict(lifted == id(old.name())? && lifted.as_v31() == Some(old))?;
    }
    for &listed in v32::objects() {
        verdict(id(listed.name())? == listed)?;
    }
    for (name, _) in ADDITIONS {
        verdict(v31::intrinsic(name).is_none() && id(name)?.as_v31().is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-NUMGLOBAL-IDS-1
#[test]
fn canonical_intrinsic_names_only() -> Result<(), &'static str> {
    for name in [
        "Number.parseFloat",
        "Number.parseInt",
        "ParseInt",
        "parseInt\0",
        "isNaN ",
    ] {
        verdict(v32::intrinsic(name).is_none())?;
    }
    for (qualified, global) in [("Number.isFinite", "isFinite"), ("Number.isNaN", "isNaN")] {
        let numeric_method = id(qualified)?;
        verdict(
            numeric_method != id(global)? && numeric_method.as_v31() == v31::intrinsic(qualified),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-EDGES-1
#[test]
fn predecessor_graph_and_indexes_are_preserved() -> Result<(), &'static str> {
    for &old_id in v31::objects() {
        let lifted = Id::from_v31(old_id);
        let old = v31::object(old_id);
        let current = v32::object(lifted);
        verdict(
            current.prototype == old.prototype.map(Id::from_v31)
                && current.call == old.call
                && current.construct == old.construct
                && current.extensible == old.extensible
                && v32::scalar_slot(lifted) == v31::scalar_slot(old_id),
        )?;
        let expected: Vec<_> = old.own.iter().map(lift_own).collect();
        let actual: Vec<_> = current
            .own
            .iter()
            .copied()
            .filter(|row| {
                old_id.name() != "Number"
                    || !matches!(row.key, Key::String("parseFloat" | "parseInt"))
            })
            .collect();
        verdict(actual == expected)?;
        for row in &expected {
            if let Key::String(name) = row.key {
                let exact = utf16(name);
                verdict(v32::own_string(lifted, &exact) == Some(row))?;
                let mut extended = exact.clone();
                extended.push(0xd800);
                verdict(v32::own_string(lifted, &extended).is_none())?;
                for split in 0..exact.len() {
                    let shortened = &exact[..split];
                    let prior = v31::own_string(old_id, shortened).map(lift_own);
                    verdict(v32::own_string(lifted, shortened) == prior.as_ref())?;
                }
            }
        }
        for &symbol in v31::symbols() {
            let prior = v31::own_symbol(old_id, symbol).map(lift_own);
            verdict(v32::own_symbol(lifted, symbol) == prior.as_ref())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-NUMGLOBAL-GRAPH-1
#[test]
fn shared_symbol_vocabulary() -> Result<(), &'static str> {
    verdict(v32::symbols().len() == 13 && v32::symbols() == v31::symbols())?;
    for &symbol in v31::symbols() {
        verdict(v32::symbol(symbol.name()) == Some(symbol))?;
        for spelling in [
            format!("{}\0", symbol.name()),
            format!("{} ", symbol.name()),
        ] {
            verdict(v32::symbol(&spelling) == v31::symbol(&spelling))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-NUMGLOBAL-EDGES-1
#[test]
fn number_own_key_order() -> Result<(), &'static str> {
    let expected = [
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
        "parseFloat",
        "parseInt",
        "POSITIVE_INFINITY",
        "prototype",
    ]
    .map(Key::String);
    let actual: Vec<_> = v32::object(id("Number")?)
        .own
        .iter()
        .map(|row| row.key)
        .collect();
    verdict(actual == expected)
}

// check: INTRINSIC-NUMGLOBAL-EDGES-1, INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-GLOBALS-1
#[test]
fn number_parser_aliases_and_exact_keys() -> Result<(), &'static str> {
    for name in ["parseFloat", "parseInt"] {
        let target = id(name)?;
        let exact = utf16(name);
        let mut surrogate_suffix = exact.clone();
        surrogate_suffix.push(0xd800);
        let variants = [
            utf16(&name.to_ascii_uppercase()),
            utf16(&format!("Number.{name}")),
            surrogate_suffix,
        ];
        for owner in ["Number", "Number.prototype", "Object", "BigInt"] {
            let owner_id = id(owner)?;
            let row = frozen_row(name, Value::Object(target));
            let expected = if owner == "Number" { Some(&row) } else { None };
            verdict(v32::own_string(owner_id, &exact) == expected)?;
            for variant in &variants {
                verdict(v32::own_string(owner_id, variant).is_none())?;
            }
        }
        let recipe = v32::initial_globals()
            .iter()
            .find(|recipe| recipe.name == name);
        verdict(recipe == Some(&frozen_recipe(name, target)))?;
    }
    Ok(())
}

// check: INTRINSIC-NUMGLOBAL-FUNCTIONS-1
#[test]
fn new_native_function_records() -> Result<(), &'static str> {
    let function_prototype = id("Function.prototype")?;
    for (name, length) in ADDITIONS {
        let id = id(name)?;
        let current = v32::object(id);
        let expected = [
            frozen_row("length", Value::NumberBits(length)),
            frozen_row("name", Value::String(name)),
        ];
        verdict(
            current.prototype == Some(function_prototype)
                && current.call == Dispatch::Native
                && current.construct == Dispatch::Absent
                && !current.extensible
                && current.own == expected
                && v32::scalar_slot(id).is_none(),
        )?;
        for row in &expected {
            if let Key::String(key) = row.key {
                verdict(v32::own_string(id, &utf16(key)) == Some(row))?;
            }
        }
        for key in ["Length", "prototype", "name\0"] {
            verdict(v32::own_string(id, &utf16(key)).is_none())?;
        }
        for &symbol in v32::symbols() {
            verdict(v32::own_symbol(id, symbol).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-NUMGLOBAL-GLOBALS-1
#[test]
fn complete_initial_global_recipes() -> Result<(), &'static str> {
    let old = v31::initial_globals();
    let actual = v32::initial_globals();
    verdict(old.len() == 33 && actual.len() == 37)?;
    for (old, actual) in old.iter().zip(actual) {
        let value = match old.value {
            v31::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v31::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v31::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        verdict(
            *actual
                == Global {
                    name: old.name,
                    value,
                    writable: old.writable,
                    enumerable: old.enumerable,
                    configurable: old.configurable,
                },
        )?;
    }
    for ((name, _), actual) in ADDITIONS.into_iter().zip(&actual[old.len()..]) {
        verdict(*actual == frozen_recipe(name, id(name)?))?;
    }
    Ok(())
}

// check: INTRINSIC-NUMGLOBAL-PROTECT-1
#[test]
fn exact_union_of_protected_names() -> Result<(), &'static str> {
    for name in v31::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function"])
        .chain(ADDITIONS.map(|(name, _)| name))
    {
        verdict(v32::is_protected(&utf16(name)))?;
    }
    for name in ["Number.parseFloat", "Number.parseInt"]
        .into_iter()
        .map(str::to_owned)
        .chain(
            ADDITIONS
                .into_iter()
                .flat_map(|(name, _)| [format!("\u{feff}{name}"), format!("{name}\0")]),
        )
    {
        verdict(!v32::is_protected(&utf16(&name)))?;
    }
    let added: Vec<_> = ADDITIONS.map(|(name, _)| utf16(name)).into();
    let mut seed = 0x7499_b821_u32;
    for name in v31::objects()
        .iter()
        .map(|id| id.name())
        .chain(ADDITIONS.map(|(name, _)| name))
    {
        let mut words = utf16(name);
        verdict(
            v32::is_protected(&words) == (v31::is_protected(&words) || added.contains(&words)),
        )?;
        for _ in 0..8 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let index = (seed as usize) % words.len();
            let previous = words[index];
            words[index] = (seed >> 16) as u16;
            verdict(
                v32::is_protected(&words) == (v31::is_protected(&words) || added.contains(&words)),
            )?;
            words[index] = previous;
        }
    }
    verdict(v32::is_protected(&[]) == v31::is_protected(&[]))
}
