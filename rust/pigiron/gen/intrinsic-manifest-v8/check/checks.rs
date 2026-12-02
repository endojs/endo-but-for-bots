#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, DefaultHasher};

use pigiron_intrinsic_manifest_v7 as v7;
use pigiron_intrinsic_manifest_v8 as v8;
use v8::{Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value};

type IdSet = HashSet<Id, BuildHasherDefault<DefaultHasher>>;

// Rows from the specification's canonical method table.
const METHODS: [(&str, &str, &str, &str, u64); 4] = [
    (
        "Array.isArray",
        "Array",
        "isArray",
        "isArray",
        0x3ff0_0000_0000_0000,
    ),
    (
        "Array.prototype.forEach",
        "Array.prototype",
        "forEach",
        "forEach",
        0x3ff0_0000_0000_0000,
    ),
    (
        "Array.prototype.pop",
        "Array.prototype",
        "pop",
        "pop",
        0x0000_0000_0000_0000,
    ),
    (
        "Array.prototype.push",
        "Array.prototype",
        "push",
        "push",
        0x3ff0_0000_0000_0000,
    ),
];

const ARRAY_KEYS: &[&str] = &["length", "name", "prototype", "isArray"];
const PROTOTYPE_KEYS: &[&str] = &[
    "length",
    "constructor",
    "entries",
    "forEach",
    "join",
    "keys",
    "map",
    "pop",
    "push",
    "values",
];

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn lookup(name: &str) -> Result<Id, &'static str> {
    v8::intrinsic(name).ok_or("specgraph assertion")
}

fn utf16(input: &str) -> Vec<u16> {
    input.encode_utf16().collect()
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

fn lift_value(value: v7::Value) -> Value {
    match value {
        v7::Value::Undefined => Value::Undefined,
        v7::Value::NumberBits(bits) => Value::NumberBits(bits),
        v7::Value::String(string) => Value::String(string),
        v7::Value::Object(id) => Value::Object(Id::from_v7(id)),
        v7::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(old: &v7::OwnProperty) -> OwnProperty {
    let property = match old.property {
        v7::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v7::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v7),
            set: set.map(Id::from_v7),
        },
    };
    OwnProperty {
        key: old.key,
        enumerable: old.enumerable,
        configurable: old.configurable,
        property,
    }
}

fn lift_global(old: &v7::Global) -> Global {
    let value = match old.value {
        v7::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v7::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v7::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: old.name,
        value,
        writable: old.writable,
        enumerable: old.enumerable,
        configurable: old.configurable,
    }
}

fn verify_queries(id: Id, descriptors: &[OwnProperty]) -> Result<(), &'static str> {
    for descriptor in descriptors {
        let result = match descriptor.key {
            Key::String(name) => v8::own_string(id, &utf16(name)),
            Key::Symbol(symbol) => v8::own_symbol(id, symbol),
        };
        verdict(result == Some(descriptor))?;
    }
    Ok(())
}

fn canonical(id: Id, set: &IdSet) -> bool {
    set.contains(&id) && v8::intrinsic(id.name()) == Some(id)
}

fn value_is_closed(value: Value, set: &IdSet) -> bool {
    match value {
        Value::Object(id) => canonical(id, set),
        Value::Symbol(id) => v8::symbols().contains(&id) && v8::symbol(id.name()) == Some(id),
        Value::Undefined | Value::NumberBits(_) | Value::String(_) => true,
    }
}

// check: INTRINSIC-V8-ID-1
#[test]
fn identity_merge_round_trips_and_rejects_inexact_names() -> Result<(), &'static str> {
    let previous = v7::objects().iter().copied();
    let additions = METHODS.map(|(identity, _, _, _, _)| identity);
    let mut expected: Vec<_> = previous
        .clone()
        .map(v7::Id::name)
        .chain(additions)
        .collect();
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let actual = v8::objects();
    let identities: IdSet = actual.iter().copied().collect();

    verdict(v8::PROFILE == "locked-realm-bootstrap-v8")?;
    verdict(actual.iter().copied().map(Id::name).eq(expected))?;
    verdict(identities.len() == actual.len())?;
    for old in previous {
        let id = Id::from_v7(old);
        verdict(id.name() == old.name() && id.as_v7() == Some(old))?;
        verdict(canonical(id, &identities))?;
    }
    for name in additions {
        let id = lookup(name)?;
        verdict(id.name() == name && id.as_v7().is_none() && canonical(id, &identities))?;
    }
    for name in [
        "array.isArray",
        "Array.prototype.foreach",
        "Array.prototype.push\0",
        "\u{feff}Array.isArray",
    ] {
        verdict(v8::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V8-SHAPE-1
#[test]
fn array_owners_have_exact_order_and_the_original_iterator_alias() -> Result<(), &'static str> {
    let array = lookup("Array")?;
    let proto = lookup("Array.prototype")?;
    let values = lookup("Array.prototype.values")?;
    let iterator = v7::symbol("iterator").ok_or("missing predecessor iterator symbol")?;
    verdict(
        v8::object(array)
            .own
            .iter()
            .map(|row| row.key)
            .eq(ARRAY_KEYS.iter().copied().map(Key::String)),
    )?;
    verdict(
        v8::object(proto)
            .own
            .iter()
            .map(|row| row.key)
            .eq(PROTOTYPE_KEYS
                .iter()
                .copied()
                .map(Key::String)
                .chain([Key::Symbol(iterator)])),
    )?;
    let expected_alias = frozen(Key::Symbol(iterator), Value::Object(values));
    verdict(v8::own_symbol(proto, iterator) == Some(&expected_alias))?;
    verdict(
        v8::own_string(proto, &utf16("values"))
            == Some(&frozen(Key::String("values"), Value::Object(values))),
    )?;
    for symbol in v7::symbols().iter().copied() {
        verdict(v8::own_symbol(array, symbol).is_none())?;
        if symbol != iterator {
            verdict(v8::own_symbol(proto, symbol).is_none())?;
        }
    }
    for absent in ["iterator", "Symbol.iterator", "isArray", "toString"] {
        verdict(v8::own_string(proto, &utf16(absent)).is_none())?;
    }
    for absent in ["entries", "forEach", "pop", "push", "call"] {
        verdict(v8::own_string(array, &utf16(absent)).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V8-SHAPE-1
#[test]
fn each_added_method_has_one_frozen_owner_edge_and_frozen_metadata() -> Result<(), &'static str> {
    let prototype = lookup("Function.prototype")?;
    for (identity, owner, key, name, bits) in METHODS {
        let method = lookup(identity)?;
        let owner = lookup(owner)?;
        verdict(
            v8::own_string(owner, &utf16(key))
                == Some(&frozen(Key::String(key), Value::Object(method))),
        )?;

        let row = v8::object(method);
        let own = [
            frozen(Key::String("length"), Value::NumberBits(bits)),
            frozen(Key::String("name"), Value::String(name)),
        ];
        verdict(
            row.prototype == Some(prototype)
                && row.call == Dispatch::Native
                && row.construct == Dispatch::Absent
                && !row.extensible
                && row.own == own,
        )?;
        verify_queries(method, &own)?;
        for missing in ["call", "prototype", "Length", "name\0", "\u{feff}name"] {
            verdict(v8::own_string(method, &utf16(missing)).is_none())?;
        }
        for symbol in v7::symbols().iter().copied() {
            verdict(v8::own_symbol(method, symbol).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V8-GRAPH-1
#[test]
fn predecessors_preserve_all_fields_except_the_four_inserted_edges() -> Result<(), &'static str> {
    for old in v7::objects().iter().copied() {
        let id = Id::from_v7(old);
        let before = v7::object(old);
        let after = v8::object(id);
        verdict(
            after.prototype == before.prototype.map(Id::from_v7)
                && after.call == before.call
                && after.construct == before.construct
                && after.extensible == before.extensible,
        )?;
        let retained = after.own.iter().filter(|row| {
            !METHODS
                .iter()
                .any(|(_, owner, key, _, _)| *owner == old.name() && row.key == Key::String(key))
        });
        let expected: Vec<_> = before.own.iter().map(lift_property).collect();
        verdict(retained.eq(expected.iter()))?;
        verify_queries(id, &expected)?;
    }
    Ok(())
}

// check: INTRINSIC-V8-GRAPH-1, INTRINSIC-V8-ID-1
#[test]
fn every_reference_closes_over_the_canonical_object_or_symbol_set() -> Result<(), &'static str> {
    let set: IdSet = v8::objects().iter().copied().collect();
    for id in v8::objects().iter().copied() {
        let row = v8::object(id);
        if let Some(prototype) = row.prototype {
            verdict(canonical(prototype, &set))?;
        }
        for descriptor in row.own {
            if let Key::Symbol(symbol) = descriptor.key {
                verdict(value_is_closed(Value::Symbol(symbol), &set))?;
            }
            match descriptor.property {
                Property::Data { value, .. } => verdict(value_is_closed(value, &set))?,
                Property::Accessor { get, set: setter } => {
                    verdict(
                        get.into_iter()
                            .chain(setter)
                            .all(|edge| canonical(edge, &set)),
                    )?;
                }
            }
        }
    }
    for global in v8::initial_globals() {
        if let GlobalValue::Static(value) = global.value {
            verdict(value_is_closed(value, &set))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V8-GLOBALS-1
#[test]
fn global_recipes_preserve_flags_order_and_canonical_array_and_math() -> Result<(), &'static str> {
    let expected: Vec<_> = v7::initial_globals().iter().map(lift_global).collect();
    let actual = v8::initial_globals();
    verdict(actual == expected)?;
    let array = lookup("Array")?;
    let math = lookup("Math")?;
    for (name, id) in [("Array", array), ("Math", math)] {
        verdict(
            actual
                .iter()
                .find(|global| global.name == name)
                .map(|global| global.value)
                == Some(GlobalValue::Static(Value::Object(id))),
        )?;
        let old = v7::intrinsic(name).ok_or("missing predecessor root")?;
        verdict(id == Id::from_v7(old))?;
    }
    let old_max = v7::intrinsic("Math.max").ok_or("missing predecessor Math.max")?;
    let max = lookup("Math.max")?;
    verdict(max == Id::from_v7(old_max))?;
    verdict(
        v8::own_string(math, &utf16("max"))
            == Some(&frozen(Key::String("max"), Value::Object(max))),
    )
}

// check: INTRINSIC-V8-GLOBALS-1
#[test]
fn protection_and_symbols_preserve_exact_predecessor_tokens() -> Result<(), &'static str> {
    for name in v7::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain(["eval", "Function"])
    {
        verdict(v7::is_protected(&utf16(name)))?;
        verdict(v8::is_protected(&utf16(name)))?;
        for variant in [
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            name.to_ascii_lowercase(),
        ] {
            verdict(v8::is_protected(&utf16(&variant)) == v7::is_protected(&utf16(&variant)))?;
        }
    }
    for (identity, _, key, _, _) in METHODS {
        verdict(!v8::is_protected(&utf16(identity)) && !v8::is_protected(&utf16(key)))?;
    }
    for name in [
        &[][..],
        &[0xd800],
        &[0xdfff],
        &[0x0041, 0xd800, 0x0072, 0x0061, 0x0079],
    ] {
        verdict(v8::is_protected(name) == v7::is_protected(name))?;
    }
    verdict(v8::symbols() == v7::symbols())?;
    for symbol in v7::symbols().iter().copied() {
        let name = symbol.name();
        verdict(v8::symbol(name) == Some(symbol))?;
        for variant in [
            format!("Symbol.{name}"),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
        ] {
            verdict(v8::symbol(&variant) == v7::symbol(&variant))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V8-SHAPE-1
#[test]
fn exact_utf16_lookups_agree_with_the_owner_descriptor_model() -> Result<(), &'static str> {
    // Mutate every position of every valid key, including with unpaired surrogates.
    let mut state = 0x8a9d_e72b_u32;
    for owner in ["Array", "Array.prototype"] {
        let id = lookup(owner)?;
        let own = v8::object(id).own;
        for row in own {
            let Key::String(name) = row.key else { continue };
            let key = utf16(name);
            for index in 0..key.len() {
                for replacement in [0, 0xfeff, 0xd800, 0xdfff, {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (state >> 16) as u16
                }] {
                    let mut mutated = key.clone();
                    mutated[index] = replacement;
                    let expected = own.iter().find(|candidate| {
                        matches!(candidate.key, Key::String(string) if string.encode_utf16().eq(mutated.iter().copied()))
                    });
                    verdict(v8::own_string(id, &mutated) == expected)?;
                }
            }
        }
    }
    Ok(())
}

// The same checks also serve as an ordinary wasm32-wasip1 consumer.
// Its imports are inspected separately from the Rust test harness.
// check: INTRINSIC-V8-HOST-1
#[test]
fn metadata_vectors_run_without_guest_or_platform_services() -> Result<(), &'static str> {
    identity_merge_round_trips_and_rejects_inexact_names()?;
    array_owners_have_exact_order_and_the_original_iterator_alias()?;
    each_added_method_has_one_frozen_owner_edge_and_frozen_metadata()?;
    predecessors_preserve_all_fields_except_the_four_inserted_edges()?;
    every_reference_closes_over_the_canonical_object_or_symbol_set()?;
    global_recipes_preserve_flags_order_and_canonical_array_and_math()?;
    protection_and_symbols_preserve_exact_predecessor_tokens()?;
    exact_utf16_lookups_agree_with_the_owner_descriptor_model()
}
