#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v8 as v8;
use pigiron_intrinsic_manifest_v9 as v9;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

type Verdict = Result<(), &'static str>;

const ASSERTION: &str = "specgraph assertion";
const MATH_KEYS: &[&str] = &[
    "E", "LN10", "LN2", "LOG10E", "LOG2E", "PI", "SQRT1_2", "SQRT2", "abs", "ceil", "clz32",
    "floor", "fround", "f16round", "imul", "max", "min", "pow", "round", "sign", "sqrt", "trunc",
];

fn verify(passed: bool) -> Verdict {
    passed.then_some(()).ok_or(ASSERTION)
}

fn hash(id: v9::Id) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn frozen(key: v9::Key, value: v9::Value) -> v9::OwnProperty {
    v9::OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: v9::Property::Data {
            value,
            writable: false,
        },
    }
}

fn lift_value(value: v8::Value) -> v9::Value {
    match value {
        v8::Value::Undefined => v9::Value::Undefined,
        v8::Value::NumberBits(bits) => v9::Value::NumberBits(bits),
        v8::Value::String(text) => v9::Value::String(text),
        v8::Value::Object(id) => v9::Value::Object(v9::Id::from_v8(id)),
        v8::Value::Symbol(id) => v9::Value::Symbol(id),
    }
}

fn lift_property(own: &v8::OwnProperty) -> v9::OwnProperty {
    let property = match own.property {
        v8::Property::Data { value, writable } => v9::Property::Data {
            value: lift_value(value),
            writable,
        },
        v8::Property::Accessor { get, set } => v9::Property::Accessor {
            get: get.map(v9::Id::from_v8),
            set: set.map(v9::Id::from_v8),
        },
    };
    v9::OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

fn resolve(id: v9::Id) -> Verdict {
    verify(v9::objects().contains(&id) && v9::intrinsic(id.name()) == Some(id))
}

fn resolve_property(property: v9::Property) -> Verdict {
    match property {
        v9::Property::Data {
            value: v9::Value::Object(id),
            ..
        } => resolve(id),
        v9::Property::Accessor { get, set } => get.into_iter().chain(set).try_for_each(resolve),
        v9::Property::Data { .. } => Ok(()),
    }
}

fn key_is(key: v9::Key, query: &[u16]) -> bool {
    match key {
        v9::Key::String(name) => name.encode_utf16().eq(query.iter().copied()),
        v9::Key::Symbol(_) => false,
    }
}

fn check_string_lookup(id: v9::Id, query: &[u16]) -> Verdict {
    verify(
        v9::own_string(id, query) == v9::object(id).own.iter().find(|row| key_is(row.key, query)),
    )
}

fn arbitrary_units(seed: &mut u32, length: usize) -> Vec<u16> {
    (0..length)
        .map(|_| {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 17;
            *seed ^= *seed << 5;
            (*seed >> 16) as u16
        })
        .collect()
}

fn near_spellings(name: &str) -> [Vec<u16>; 5] {
    let mut nul = units(name);
    nul.push(0);
    let mut surrogate = units(name);
    surrogate.push(0xd800);
    [
        units(&name.to_ascii_uppercase()),
        units(&format!("\u{feff}{name}")),
        units(&format!(" {name}")),
        nul,
        surrogate,
    ]
}

// check: INTRINSIC-V9-ID-1
#[test]
fn sorted_identities_and_bridge() -> Result<(), &'static str> {
    verify(v9::PROFILE == "locked-realm-bootstrap-v9")?;
    let mut expected: Vec<_> = v8::objects().iter().map(|id| id.name()).collect();
    expected.push("Math.pow");
    expected.sort_unstable();
    verify(v9::objects().iter().map(|id| id.name()).eq(expected))?;

    for &previous in v8::objects() {
        let lifted = v9::Id::from_v8(previous);
        verify(lifted.as_v8() == Some(previous))?;
        verify(v9::intrinsic(previous.name()) == Some(lifted))?;
    }
    let pow = v9::intrinsic("Math.pow").ok_or(ASSERTION)?;
    for &id in v9::objects() {
        verify(v9::intrinsic(id.name()) == Some(id))?;
        match id.as_v8() {
            Some(previous) => verify(v9::Id::from_v8(previous) == id && id != pow)?,
            None => verify(id == pow)?,
        }
    }

    for name in ["math.pow", "Math.POW", "Math.pow\0", "\u{feff}Math.pow"] {
        verify(v9::intrinsic(name).is_none())?;
    }
    let math = v9::intrinsic("Math").ok_or(ASSERTION)?;
    let edge = v9::own_string(math, &units("pow")).ok_or(ASSERTION)?;
    let v9::Property::Data {
        value: v9::Value::Object(target),
        ..
    } = edge.property
    else {
        return Err(ASSERTION);
    };
    verify(target == pow && hash(target) == hash(pow))
}

// check: INTRINSIC-V9-SHAPE-1
#[test]
fn frozen_math_and_pow_shape() -> Result<(), &'static str> {
    let math = v9::intrinsic("Math").ok_or(ASSERTION)?;
    let pow = v9::intrinsic("Math.pow").ok_or(ASSERTION)?;
    let function_prototype = v9::intrinsic("Function.prototype").ok_or(ASSERTION)?;
    let previous_tag = v8::symbol("toStringTag").ok_or("missing v8 toStringTag symbol")?;
    let own = v9::object(math).own;
    verify(own.len() == MATH_KEYS.len() + 1)?;
    for (row, &name) in own.iter().zip(MATH_KEYS) {
        verify(row.key == v9::Key::String(name))?;
    }

    let edge = frozen(v9::Key::String("pow"), v9::Value::Object(pow));
    verify(own.get(17) == Some(&edge))?;
    verify(v9::own_string(math, &units("pow")) == Some(&edge))?;

    let tag = frozen(v9::Key::Symbol(previous_tag), v9::Value::String("Math"));
    verify(own.last() == Some(&tag))?;
    verify(v9::own_symbol(math, previous_tag) == Some(&tag))?;

    let function = v9::object(pow);
    verify(function.prototype == Some(function_prototype))?;
    verify(function.call == v9::Dispatch::Native)?;
    verify(function.construct == v9::Dispatch::Absent)?;
    verify(!function.extensible)?;
    verify(
        function.own
            == [
                frozen(
                    v9::Key::String("length"),
                    v9::Value::NumberBits(0x4000_0000_0000_0000),
                ),
                frozen(v9::Key::String("name"), v9::Value::String("pow")),
            ],
    )?;

    for query in near_spellings("pow") {
        verify(v9::own_string(math, &query).is_none())?;
    }
    for name in ["call", "prototype", "pow"] {
        verify(v9::own_string(pow, &units(name)).is_none())?;
    }
    for &id in v8::symbols() {
        verify(v9::own_symbol(pow, id).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V9-GRAPH-1
#[test]
fn predecessor_graph_and_edge_closure() -> Result<(), &'static str> {
    for &previous in v8::objects() {
        let original = v8::object(previous);
        let lifted = v9::object(v9::Id::from_v8(previous));
        verify(lifted.prototype == original.prototype.map(v9::Id::from_v8))?;
        verify(lifted.call == original.call && lifted.construct == original.construct)?;
        verify(lifted.extensible == original.extensible)?;
        let actual = lifted
            .own
            .iter()
            .copied()
            .filter(|row| previous.name() != "Math" || row.key != v9::Key::String("pow"));
        verify(actual.eq(original.own.iter().map(lift_property)))?;
    }
    for &id in v9::objects() {
        let row = v9::object(id);
        if let Some(proto) = row.prototype {
            resolve(proto)?;
        }
        for descriptor in row.own {
            resolve_property(descriptor.property)?;
        }
    }
    for global in v9::initial_globals() {
        if let v9::GlobalValue::Static(v9::Value::Object(id)) = global.value {
            resolve(id)?;
        }
    }
    let array = v9::intrinsic("Array.prototype").ok_or(ASSERTION)?;
    let values = v9::intrinsic("Array.prototype.values").ok_or(ASSERTION)?;
    let iterator = v8::symbol("iterator").ok_or("missing v8 iterator symbol")?;
    verify(matches!(
        v9::own_symbol(array, iterator).map(|row| row.property),
        Some(v9::Property::Data { value: v9::Value::Object(id), .. }) if id == values
    ))
}

// check: INTRINSIC-V9-SHAPE-1, INTRINSIC-V9-GRAPH-1, INTRINSIC-V9-HOST-1
#[test]
fn exact_own_lookup_matches_key_enumeration() -> Result<(), &'static str> {
    let mut seed = 0xe0a4_83d1;
    for &id in v9::objects() {
        let own = v9::object(id).own;
        for row in own {
            if let v9::Key::String(name) = row.key {
                verify(v9::own_string(id, &units(name)) == Some(row))?;
                for query in near_spellings(name) {
                    check_string_lookup(id, &query)?;
                }
            }
        }
        if let Some(prototype) = v9::object(id).prototype {
            for row in v9::object(prototype).own {
                if let v9::Key::String(name) = row.key {
                    check_string_lookup(id, &units(name))?;
                }
            }
        }
        for &symbol in v8::symbols() {
            verify(
                v9::own_symbol(id, symbol)
                    == own.iter().find(|row| row.key == v9::Key::Symbol(symbol)),
            )?;
            check_string_lookup(id, &units(symbol.name()))?;
        }
        for length in [0, 1, 2, 3, 4, 5, 8, 16, 64, 65] {
            let query = arbitrary_units(&mut seed, length);
            check_string_lookup(id, &query)?;
        }
        for query in [
            &[0xd800][..],
            &[0xdc00][..],
            &[0xdbff, 0xdfff][..],
            &[0xfffd][..],
        ] {
            check_string_lookup(id, query)?;
        }
    }
    Ok(())
}

fn check_protected_lookup(query: &[u16]) -> Verdict {
    verify(v9::is_protected(query) == v8::is_protected(query))
}

// check: INTRINSIC-V9-GLOBALS-1
#[test]
fn global_recipes_symbols_and_protection() -> Result<(), &'static str> {
    let expected = v8::initial_globals().iter().map(|global| v9::Global {
        name: global.name,
        value: match global.value {
            v8::GlobalValue::Static(value) => v9::GlobalValue::Static(lift_value(value)),
            v8::GlobalValue::CompartmentGlobal => v9::GlobalValue::CompartmentGlobal,
            v8::GlobalValue::CompartmentConstructor => v9::GlobalValue::CompartmentConstructor,
        },
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    });
    verify(v9::initial_globals().iter().copied().eq(expected))?;
    verify(v9::symbols() == v8::symbols())?;
    for symbol in v8::symbols() {
        let name = symbol.name();
        verify(v9::symbol(name) == Some(*symbol))?;
        for query in [
            name.to_ascii_uppercase(),
            format!("Symbol.{name}"),
            format!("\u{feff}{name}"),
            format!("{name}\0"),
        ] {
            verify(v9::symbol(&query) == v8::symbol(&query))?;
        }
    }

    let mut seed = 0x7654_3201;
    for name in v8::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain([
            "eval",
            "Function",
            "",
            "pow",
            "Math.pow",
            "globalthis",
            "globalThis",
            "__proto__",
            "constructor",
            "Symbol.toStringTag",
        ])
    {
        check_protected_lookup(&units(name))?;
        for query in near_spellings(name) {
            check_protected_lookup(&query)?;
        }
    }
    for length in 0..=64 {
        let query = arbitrary_units(&mut seed, length);
        check_protected_lookup(&query)?;
    }

    let math = v9::intrinsic("Math").ok_or(ASSERTION)?;
    let pow = v9::intrinsic("Math.pow").ok_or(ASSERTION)?;
    let global = v9::initial_globals()
        .iter()
        .find(|global| global.name == "Math")
        .ok_or(ASSERTION)?;
    let v9::GlobalValue::Static(v9::Value::Object(global_id)) = global.value else {
        return Err(ASSERTION);
    };
    verify(global_id == math)?;
    let edge = frozen(v9::Key::String("pow"), v9::Value::Object(pow));
    verify(v9::own_string(global_id, &units("pow")) == Some(&edge))
}
