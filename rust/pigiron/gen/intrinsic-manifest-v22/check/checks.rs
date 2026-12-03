#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v21 as v21;
use pigiron_intrinsic_manifest_v22 as v22;

const METHOD: &str = "TypedArray.prototype.set";
const OWNER: &str = "TypedArray.prototype";
const CONCRETE: &str = "Uint8Array.prototype";

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<v22::Id, &'static str> {
    v22::intrinsic(name).ok_or("specgraph assertion")
}

fn lift_id(id: Option<v21::Id>) -> Option<v22::Id> {
    id.map(v22::Id::from_v21)
}

fn lift_value(value: v21::Value) -> v22::Value {
    match value {
        v21::Value::Undefined => v22::Value::Undefined,
        v21::Value::NumberBits(bits) => v22::Value::NumberBits(bits),
        v21::Value::String(string) => v22::Value::String(string),
        v21::Value::Object(object) => v22::Value::Object(v22::Id::from_v21(object)),
        v21::Value::Symbol(symbol) => v22::Value::Symbol(symbol),
    }
}

fn lift_descriptor(old: &v21::OwnProperty) -> v22::OwnProperty {
    let property = match old.property {
        v21::Property::Data { value, writable } => v22::Property::Data {
            value: lift_value(value),
            writable,
        },
        v21::Property::Accessor { get, set } => v22::Property::Accessor {
            get: lift_id(get),
            set: lift_id(set),
        },
    };
    v22::OwnProperty {
        key: old.key,
        enumerable: old.enumerable,
        configurable: old.configurable,
        property,
    }
}

fn lift_global(old: &v21::Global) -> v22::Global {
    let value = match old.value {
        v21::GlobalValue::Static(value) => v22::GlobalValue::Static(lift_value(value)),
        v21::GlobalValue::CompartmentGlobal => v22::GlobalValue::CompartmentGlobal,
        v21::GlobalValue::CompartmentConstructor => v22::GlobalValue::CompartmentConstructor,
    };
    v22::Global {
        name: old.name,
        value,
        writable: old.writable,
        enumerable: old.enumerable,
        configurable: old.configurable,
    }
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn data(key: &'static str, value: v22::Value) -> v22::OwnProperty {
    v22::OwnProperty {
        key: v22::Key::String(key),
        enumerable: false,
        configurable: false,
        property: v22::Property::Data {
            value,
            writable: false,
        },
    }
}

// check: INTRINSIC-TA-SET-ID-1, INTRINSIC-TA-SET-API-1
#[test]
fn canonical_names_and_revision_mapping() -> Result<(), &'static str> {
    let old_ids = v21::objects();
    let ids = v22::objects();
    verdict(v22::PROFILE == "locked-realm-bootstrap-v22")?;
    verdict(old_ids.len() == 216 && ids.len() == 217)?;
    let method = id(METHOD)?;
    verdict(method.as_v21().is_none() && v21::intrinsic(METHOD).is_none())?;
    let expected = old_ids
        .iter()
        .copied()
        .map(v21::Id::name)
        .chain([METHOD])
        .collect::<std::collections::BTreeSet<_>>();
    verdict(expected.iter().copied().eq(ids.iter().map(|id| id.name())))?;
    verdict(ids.windows(3).any(|neighbors| {
        neighbors.iter().map(|id| id.name()).eq([
            "TypedArray.prototype.keys",
            METHOD,
            "TypedArray.prototype.subarray",
        ])
    }))?;
    for &old in old_ids {
        let new = v22::Id::from_v21(old);
        verdict(new.name() == old.name())?;
        verdict(new.as_v21() == Some(old))?;
        verdict(v21::intrinsic(old.name()) == Some(old))?;
        verdict(v22::intrinsic(old.name()) == Some(new))?;
    }
    for &new in ids {
        verdict(v22::intrinsic(new.name()) == Some(new))?;
        match new.as_v21() {
            Some(old) => verdict(new != method && v22::Id::from_v21(old) == new)?,
            None => verdict(new == method)?,
        }
    }
    Ok(())
}

// check: INTRINSIC-TA-SET-ID-1
#[test]
fn preserves_all_inherited_object_rows() -> Result<(), &'static str> {
    for &old_id in v21::objects() {
        let new_id = v22::Id::from_v21(old_id);
        let old = v21::object(old_id);
        let new = v22::object(new_id);
        verdict(new.prototype == lift_id(old.prototype))?;
        verdict(new.call == old.call && new.construct == old.construct)?;
        verdict(new.extensible == old.extensible)?;
        verdict(v22::scalar_slot(new_id) == v21::scalar_slot(old_id))?;
        let retained = new.own.iter().copied().filter(|descriptor| {
            old_id.name() != OWNER || descriptor.key != v22::Key::String("set")
        });
        verdict(retained.eq(old.own.iter().map(lift_descriptor)))?;
    }
    Ok(())
}

// check: INTRINSIC-TA-SET-ID-1, INTRINSIC-TA-SET-API-1
#[test]
fn preserves_globals_symbols_and_protected_names() -> Result<(), &'static str> {
    let globals = v22::initial_globals();
    let old_globals = v21::initial_globals();
    // Recipe preservation is keyed by global name; compare the flags and value
    // without depending on a global order.
    verdict(globals.len() == 30 && old_globals.len() == 30)?;
    for old in old_globals {
        let lifted = lift_global(old);
        let by_name = globals.iter().filter(|global| global.name == old.name);
        verdict(by_name.eq([&lifted]))?;
    }
    let symbols: &[v21::SymbolId] = v22::symbols();
    let old_symbols = v21::symbols();
    verdict(symbols.len() == 13 && old_symbols.len() == 13)?;
    for &old in old_symbols {
        verdict(symbols.iter().filter(|&&symbol| symbol == old).count() == 1)?;
        verdict(v22::symbol(old.name()) == Some(old))?;
    }

    let names = old_globals
        .iter()
        .map(|global| global.name)
        .chain(v21::objects().iter().map(|id| id.name()))
        .chain(old_symbols.iter().map(|symbol| symbol.name()))
        .chain([
            "",
            "set",
            METHOD,
            "constructor",
            "globalThis",
            "Infinity",
            "__proto__",
        ]);
    for name in names {
        let mut key = utf16(name);
        verdict(v22::is_protected(&key) == v21::is_protected(&key))?;
        key.push(0);
        verdict(v22::is_protected(&key) == v21::is_protected(&key))?;
        key[0] = 0xd800;
        verdict(v22::is_protected(&key) == v21::is_protected(&key))?;
    }
    Ok(())
}

// check: INTRINSIC-TA-SET-SHAPE-1
#[test]
fn method_has_exact_locked_callable_metadata() -> Result<(), &'static str> {
    let method = id(METHOD)?;
    let object = v22::object(method);
    let expected = [
        data("length", v22::Value::NumberBits(0x3ff0_0000_0000_0000)),
        data("name", v22::Value::String("set")),
    ];
    verdict(object.prototype == Some(id("Function.prototype")?))?;
    verdict(object.call == v22::Dispatch::Native && object.construct == v22::Dispatch::Absent)?;
    verdict(!object.extensible && v22::scalar_slot(method).is_none())?;
    verdict(object.own == expected)?;
    for (key, descriptor) in ["length", "name"].into_iter().zip(&expected) {
        verdict(v22::own_string(method, &utf16(key)) == Some(descriptor))?;
    }
    Ok(())
}

// check: INTRINSIC-TA-SET-SHAPE-1, INTRINSIC-TA-SET-API-1
#[test]
fn shared_owner_order_alias_and_concrete_inheritance() -> Result<(), &'static str> {
    use v22::Key::{String, Symbol};

    let method = id(METHOD)?;
    let owner = id(OWNER)?;
    let concrete = id(CONCRETE)?;
    let old_owner = v21::intrinsic(OWNER).ok_or("missing v21 shared prototype")?;
    let old_values =
        v21::intrinsic("TypedArray.prototype.values").ok_or("missing v21 values method")?;
    let mut iterator = None;
    let mut string_tag = None;
    for descriptor in v21::object(old_owner).own {
        if let v21::Key::Symbol(symbol) = descriptor.key {
            if matches!(
                descriptor.property,
                v21::Property::Data { value: v21::Value::Object(value), .. } if value == old_values
            ) {
                iterator = Some(symbol);
            } else {
                string_tag = Some(symbol);
            }
        }
    }
    let iterator = iterator.ok_or("missing v21 iterator alias")?;
    let string_tag = string_tag.ok_or("missing v21 toStringTag symbol")?;
    let expected = [
        String("constructor"),
        String("buffer"),
        String("byteLength"),
        String("byteOffset"),
        String("entries"),
        String("keys"),
        String("length"),
        String("set"),
        String("subarray"),
        String("values"),
        Symbol(iterator),
        Symbol(string_tag),
    ];
    verdict(
        v22::object(owner)
            .own
            .iter()
            .map(|own| own.key)
            .eq(expected),
    )?;
    verdict(v22::object(owner).own.get(7) == Some(&data("set", v22::Value::Object(method))))?;
    verdict(
        v22::own_string(owner, &utf16("set")) == Some(&data("set", v22::Value::Object(method))),
    )?;
    let values = id("TypedArray.prototype.values")?;
    verdict(matches!(
        v22::own_symbol(owner, iterator).map(|descriptor| descriptor.property),
        Some(v22::Property::Data { value: v22::Value::Object(value), .. }) if value == values
    ))?;

    let concrete_object = v22::object(concrete);
    verdict(concrete_object.prototype == Some(owner))?;
    verdict(
        concrete_object
            .own
            .iter()
            .map(|own| own.key)
            .eq([String("constructor"), String("BYTES_PER_ELEMENT")]),
    )?;
    verdict(v22::own_string(concrete, &utf16("set")).is_none())?;
    verdict(v22::own_symbol(concrete, iterator).is_none())
}

// check: INTRINSIC-TA-SET-API-1, INTRINSIC-TA-SET-SHAPE-1
#[test]
fn exact_string_query_rejects_literal_near_misses() -> Result<(), &'static str> {
    let owner = id(OWNER)?;
    for name in [
        "",
        "set",
        "TypedArray.prototype.se",
        "xTypedArray.prototype.set",
        "TypedArray.prototype.setx",
        "typedArray.prototype.set",
        "TypedArray.prototype.Set",
        "TypedArray.prototype.set\0",
        "TypedArray.prototype.\0set",
        "\u{feff}TypedArray.prototype.set",
        "TypedArray.prototype.set\u{feff}",
        "%TypedArray.prototype.set%",
        "Uint8Array.prototype.set",
    ] {
        verdict(v22::intrinsic(name).is_none())?;
    }
    for key in [
        "",
        "se",
        "xset",
        "setx",
        "Set",
        "SET",
        "set\0",
        "se\0t",
        "\u{feff}set",
        "set\u{feff}",
    ] {
        verdict(v22::own_string(owner, &utf16(key)).is_none())?;
    }
    for surrogate in [0xd800, 0xdbff, 0xdc00, 0xdfff] {
        verdict(v22::own_string(owner, &[surrogate, 0x73, 0x65, 0x74]).is_none())?;
        verdict(v22::own_string(owner, &[0x73, surrogate, 0x65, 0x74]).is_none())?;
        verdict(v22::own_string(owner, &[0x73, 0x65, 0x74, surrogate]).is_none())?;
    }
    Ok(())
}

fn random_word(state: &mut u64) -> u64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *state >> 32
}

fn expected_string(row: &[v22::OwnProperty], query: &[u16]) -> Option<v22::OwnProperty> {
    row.iter().copied().find(|descriptor| match descriptor.key {
        v22::Key::String(key) => key.encode_utf16().eq(query.iter().copied()),
        v22::Key::Symbol(_) => false,
    })
}

// check: INTRINSIC-TA-SET-API-1
#[test]
fn matches_independent_string_and_symbol_query_model() -> Result<(), &'static str> {
    let mut state = 0x714d_761e_de42_9385;
    let mut query_names: Vec<_> = v21::objects().iter().map(|id| id.name()).collect();
    query_names.push(METHOD);
    for &old in v21::objects() {
        let new = v22::Id::from_v21(old);
        let mut expected: Vec<_> = v21::object(old).own.iter().map(lift_descriptor).collect();
        if old.name() == OWNER {
            expected.push(data("set", v22::Value::Object(id(METHOD)?)));
        }
        for symbol in v21::symbols().iter().copied() {
            let descriptor = expected
                .iter()
                .find(|own| own.key == v22::Key::Symbol(symbol));
            verdict(v22::own_symbol(new, symbol) == descriptor)?;
        }
        for descriptor in &expected {
            let v22::Key::String(key) = descriptor.key else {
                continue;
            };
            let mut query = utf16(key);
            verdict(v22::own_string(new, &query) == Some(descriptor))?;
            let position = random_word(&mut state) as usize % (query.len() + 1);
            let unit = random_word(&mut state) as u16;
            query.insert(position, unit);
            verdict(v22::own_string(new, &query).copied() == expected_string(&expected, &query))?;
            verdict(v22::is_protected(&query) == v21::is_protected(&query))?;
        }
        for _ in 0..8 {
            let mut name =
                query_names[random_word(&mut state) as usize % query_names.len()].to_owned();
            let extra =
                char::from_u32(random_word(&mut state) as u32 % 0x11_0000).unwrap_or('\u{fffd}');
            name.push(extra);
            let expected_id = if name == METHOD {
                Some(id(METHOD)?)
            } else {
                v21::intrinsic(&name).map(v22::Id::from_v21)
            };
            verdict(v22::intrinsic(&name) == expected_id)?;
        }
    }
    Ok(())
}

fn assert_copy_debug_eq<T: Clone + Copy + std::fmt::Debug + Eq + PartialEq>() {}
fn assert_hash<T: std::hash::Hash>() {}

// check: INTRINSIC-TA-SET-API-1
#[test]
fn documented_traits_and_reexport_identities_compile() -> Result<(), &'static str> {
    assert_copy_debug_eq::<v22::Id>();
    assert_copy_debug_eq::<v22::Property>();
    assert_copy_debug_eq::<v22::OwnProperty>();
    assert_copy_debug_eq::<v22::Object>();
    assert_copy_debug_eq::<v22::Value>();
    assert_copy_debug_eq::<v22::GlobalValue>();
    assert_copy_debug_eq::<v22::Global>();
    assert_copy_debug_eq::<v22::Key>();
    assert_copy_debug_eq::<v22::Dispatch>();
    assert_copy_debug_eq::<v22::ScalarSlot>();
    assert_copy_debug_eq::<v22::SymbolId>();
    assert_hash::<v22::Id>();
    assert_hash::<v22::SymbolId>();
    let _: v21::Dispatch = v22::Dispatch::Native;
    let _: v21::Key = v22::Key::String("set");
    let _: v21::ScalarSlot = v22::ScalarSlot::NumberData(0);
    let _: fn(&str) -> Option<v21::SymbolId> = v22::symbol;
    let _: fn() -> &'static [v21::SymbolId] = v22::symbols;
    Ok(())
}
