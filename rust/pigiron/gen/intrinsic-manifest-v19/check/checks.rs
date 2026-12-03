#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v18 as v18;
use pigiron_intrinsic_manifest_v19 as v19;
use std::{
    collections::{HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
};
use v19::{Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value};

const ADDITIONS: [(&str, &str, &str, u64, usize); 2] = [
    (
        "String",
        "String.fromCharCode",
        "fromCharCode",
        0x3ff0_0000_0000_0000,
        3,
    ),
    (
        "String.prototype",
        "String.prototype.slice",
        "slice",
        0x4000_0000_0000_0000,
        2,
    ),
];
const SPAN: [&str; 7] = [
    "String",
    "String.fromCharCode",
    "String.prototype",
    "String.prototype.slice",
    "String.prototype.toString",
    "String.prototype.valueOf",
    "String.prototype[@@iterator]",
];

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or("specgraph assertion")
}

fn id(name: &str) -> Result<Id, &'static str> {
    v19::intrinsic(name).ok_or("specgraph assertion")
}

fn hash(id: Id) -> u64 {
    let mut state = DefaultHasher::new();
    id.hash(&mut state);
    state.finish()
}

fn u16s(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn locked(key: Key, value: Value) -> OwnProperty {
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

fn lookup(owner: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(text) => v19::own_string(owner, &u16s(text)),
        Key::Symbol(symbol) => v19::own_symbol(owner, symbol),
    }
}

// check: INTRINSIC-STRING-ID-1
#[test]
fn scm_01_exact_catalogue_and_revision_bridge() -> Result<(), &'static str> {
    require(v19::PROFILE == "locked-realm-bootstrap-v19")?;
    let prior = v18::objects();
    require(prior.len() == 209)?;
    let mut expected: Vec<_> = prior.iter().map(|id| id.name()).collect();
    expected.extend(ADDITIONS.map(|(_, name, _, _, _)| name));
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let ids = v19::objects();
    let actual: Vec<_> = ids.iter().map(|id| id.name()).collect();
    require(ids.len() == 211 && actual == expected && actual[172..179] == SPAN)?;
    for (index, &listed) in ids.iter().enumerate() {
        require(ids[..index].iter().all(|other| *other != listed))?;
        let found = id(expected[index])?;
        require(found == listed && hash(found) == hash(listed))?;
        let old = v18::intrinsic(expected[index]);
        require(listed.as_v18() == old)?;
        if let Some(old) = old {
            let lifted = Id::from_v18(old);
            require(lifted.name() == expected[index] && lifted.as_v18() == Some(old))?;
            require(lifted == found && hash(lifted) == hash(found))?;
        }
        for miss in [
            format!(" {}", expected[index]),
            format!("{} ", expected[index]),
            format!("\u{feff}{}", expected[index]),
            format!("{}\0", expected[index]),
        ] {
            require(v19::intrinsic(&miss).is_none())?;
        }
    }
    for (_, name, _, _, _) in ADDITIONS {
        require(v18::intrinsic(name).is_none() && id(name)?.as_v18().is_none())?;
    }
    for alias in [
        "fromCharCode",
        "slice",
        "String.fromCharcode",
        "String.prototype.Slice",
        "String[.fromCharCode]",
        "",
        "String.slice",
        "String.prototype.fromCharCode",
    ] {
        require(v19::intrinsic(alias).is_none())?;
    }
    Ok(())
}

fn lift(old: v18::Id) -> Result<Id, &'static str> {
    // Use canonical lookup as the descriptor oracle, independent of from_v18.
    id(old.name())
}

fn lift_value(value: v18::Value) -> Result<Value, &'static str> {
    Ok(match value {
        v18::Value::Undefined => Value::Undefined,
        v18::Value::NumberBits(bits) => Value::NumberBits(bits),
        v18::Value::String(text) => Value::String(text),
        v18::Value::Object(old) => Value::Object(lift(old)?),
        v18::Value::Symbol(symbol) => Value::Symbol(symbol),
    })
}

fn lift_property(row: &v18::OwnProperty) -> Result<OwnProperty, &'static str> {
    Ok(OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property: match row.property {
            v18::Property::Data { value, writable } => Property::Data {
                value: lift_value(value)?,
                writable,
            },
            v18::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(lift).transpose()?,
                set: set.map(lift).transpose()?,
            },
        },
    })
}

fn lift_global(row: &v18::Global) -> Result<Global, &'static str> {
    Ok(Global {
        name: row.name,
        writable: row.writable,
        enumerable: row.enumerable,
        configurable: row.configurable,
        value: match row.value {
            v18::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)?),
            v18::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v18::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
    })
}

fn compare_own(owner: Id, expected: &[OwnProperty]) -> Result<(), &'static str> {
    require(v19::object(owner).own == expected)?;
    let mut own_keys = HashSet::new();
    for row in expected {
        require(lookup(owner, row.key) == Some(row))?;
        // Test uniqueness without imposing a Hash bound on Key.
        let key = match row.key {
            Key::String(text) => (false, text),
            Key::Symbol(symbol) => (true, symbol.name()),
        };
        require(own_keys.insert(key))?;
    }
    for &symbol in v18::symbols() {
        require(
            v19::own_symbol(owner, symbol)
                == expected.iter().find(|row| row.key == Key::Symbol(symbol)),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn scm_02_every_predecessor_row_and_both_insertions() -> Result<(), &'static str> {
    let function_prototype = id("Function.prototype")?;
    for &old_id in v18::objects() {
        let owner = lift(old_id)?;
        let before = v18::object(old_id);
        let after = v19::object(owner);
        require(after.prototype == before.prototype.map(lift).transpose()?)?;
        require(after.call == before.call && after.construct == before.construct)?;
        require(after.extensible == before.extensible)?;
        require(v19::scalar_slot(owner) == v18::scalar_slot(old_id))?;
        let mut rows = before
            .own
            .iter()
            .map(lift_property)
            .collect::<Result<Vec<_>, _>>()?;
        for (parent, canonical, name, _, position) in ADDITIONS {
            if old_id.name() == parent {
                rows.insert(
                    position,
                    locked(Key::String(name), Value::Object(id(canonical)?)),
                );
            }
        }
        compare_own(owner, &rows)?;
    }
    for (_, canonical, name, length, _) in ADDITIONS {
        let function = id(canonical)?;
        let shape = v19::object(function);
        require(shape.prototype == Some(function_prototype))?;
        require(shape.call == Dispatch::Native && shape.construct == Dispatch::Absent)?;
        require(!shape.extensible && v19::scalar_slot(function).is_none())?;
        compare_own(
            function,
            &[
                locked(Key::String("length"), Value::NumberBits(length)),
                locked(Key::String("name"), Value::String(name)),
            ],
        )?;
        for absent in ["prototype", "constructor", "call"] {
            require(lookup(function, Key::String(absent)).is_none())?;
        }
    }
    require(
        v19::object(id("String")?)
            .own
            .iter()
            .map(|row| row.key)
            .eq(["length", "name", "prototype", "fromCharCode"].map(Key::String)),
    )?;
    let iterator = v18::symbol("iterator").ok_or("predecessor iterator symbol missing")?;
    require(
        v19::object(id("String.prototype")?)
            .own
            .iter()
            .map(|row| row.key)
            .eq([
                Key::String("length"),
                Key::String("constructor"),
                Key::String("slice"),
                Key::String("toString"),
                Key::String("valueOf"),
                Key::Symbol(iterator),
            ]),
    )?;
    Ok(())
}

fn member(target: Id) -> Result<(), &'static str> {
    require(v19::objects().contains(&target) && v19::intrinsic(target.name()) == Some(target))
}

// check: INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1
#[test]
fn scm_02_closed_graph_and_globals() -> Result<(), &'static str> {
    for &owner in v19::objects() {
        let shape = v19::object(owner);
        let mut visited = HashSet::from([owner]);
        let mut current = shape.prototype;
        while let Some(next) = current {
            member(next)?;
            require(visited.insert(next))?;
            current = v19::object(next).prototype;
        }
        for row in shape.own {
            match row.property {
                Property::Data {
                    value: Value::Object(target),
                    ..
                } => member(target)?,
                Property::Accessor { get, set } => {
                    for target in [get, set].into_iter().flatten() {
                        member(target)?;
                    }
                }
                Property::Data { .. } => {}
            }
        }
    }
    let expected = v18::initial_globals()
        .iter()
        .map(lift_global)
        .collect::<Result<Vec<_>, _>>()?;
    require(expected.len() == 30 && v19::initial_globals() == expected)?;
    for row in v19::initial_globals() {
        if let GlobalValue::Static(Value::Object(target)) = row.value {
            member(target)?;
        }
    }
    Ok(())
}

fn same_protection(query: &[u16]) -> Result<(), &'static str> {
    require(v19::is_protected(query) == v18::is_protected(query))
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn scm_02_symbol_registry_and_protection_boundaries() -> Result<(), &'static str> {
    let symbols = v18::symbols();
    require(symbols.len() == 13 && v19::symbols() == symbols)?;
    for &symbol in symbols {
        let name = symbol.name();
        require(v19::symbol(name) == Some(symbol))?;
        for miss in [
            format!(" {name}"),
            format!("{name}\0"),
            name.to_ascii_uppercase(),
        ] {
            require(v19::symbol(&miss) == v18::symbol(&miss))?;
        }
    }
    for name in ["String", "RegExp", "eval"] {
        require(v19::is_protected(&u16s(name)))?;
    }
    for name in ["fromCharCode", "slice"] {
        require(!v19::is_protected(&u16s(name)))?;
    }
    for name in v18::initial_globals().iter().map(|row| row.name).chain([
        "eval",
        "Function",
        "String",
        "RegExp",
        "fromCharCode",
        "slice",
        "",
    ]) {
        let units = u16s(name);
        same_protection(&units)?;
        same_protection(&u16s(&name.to_ascii_uppercase()))?;
        same_protection(&u16s(&name.to_ascii_lowercase()))?;
        for cut in 0..=units.len() {
            same_protection(&units[..cut])?;
            same_protection(&units[cut..])?;
            for unit in [0, 0xfeff, 0xd800, 0xdfff, 0x0020] {
                let inserted: Vec<_> = units[..cut]
                    .iter()
                    .copied()
                    .chain([unit])
                    .chain(units[cut..].iter().copied())
                    .collect();
                same_protection(&inserted)?;
            }
        }
    }
    for unit in u16::MIN..=u16::MAX {
        same_protection(&[unit])?;
    }
    Ok(())
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn scm_03_exact_utf16_and_symbol_queries() -> Result<(), &'static str> {
    let from_char_code = [
        0x0066, 0x0072, 0x006f, 0x006d, 0x0043, 0x0068, 0x0061, 0x0072, 0x0043, 0x006f, 0x0064,
        0x0065,
    ];
    let slice = [0x0073, 0x006c, 0x0069, 0x0063, 0x0065];
    let owners = [id("String")?, id("String.prototype")?];
    for (i, units) in [&from_char_code[..], &slice[..]].into_iter().enumerate() {
        let (_, canonical, name, _, _) = ADDITIONS[i];
        require(
            v19::own_string(owners[i], units)
                == Some(&locked(Key::String(name), Value::Object(id(canonical)?))),
        )?;
        require(v19::own_string(owners[1 - i], units).is_none())?;
        let mut case = units.to_vec();
        case[0] ^= 0x20;
        for miss in [
            case,
            units.iter().copied().chain([0]).collect(),
            [0xfeff].into_iter().chain(units.iter().copied()).collect(),
            [0xd800].into_iter().chain(units.iter().copied()).collect(),
        ] {
            require(v19::own_string(owners[i], &miss).is_none())?;
        }
        require(v19::own_string(id(canonical)?, &u16s("call")).is_none())?;
    }
    let symbol = v18::symbol("iterator").ok_or("predecessor iterator symbol missing")?;
    require(
        v19::own_symbol(owners[1], symbol)
            == Some(&locked(
                Key::Symbol(symbol),
                Value::Object(id("String.prototype[@@iterator]")?),
            )),
    )?;
    for alias in ["iterator", "@@iterator", "[Symbol.iterator]"] {
        require(v19::own_string(owners[1], &u16s(alias)).is_none())?;
    }
    let function_prototype = id("Function.prototype")?;
    for (key, target) in [
        ("call", "Function.prototype.call"),
        ("constructor", "InertFunction"),
    ] {
        require(
            lookup(function_prototype, Key::String(key))
                == Some(&locked(Key::String(key), Value::Object(id(target)?))),
        )?;
    }
    Ok(())
}
