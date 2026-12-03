#![forbid(unsafe_code)]

use new::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};
use pigiron_intrinsic_manifest_v20 as old;
use pigiron_intrinsic_manifest_v21 as new;

const ARRAY: &str = "Array";
const PROTOTYPE: &str = "Array.prototype";
const GETTER: &str = "Array.get [@@species]";
const EVERY: &str = "Array.prototype.every";
const FILTER: &str = "Array.prototype.filter";
const SOME: &str = "Array.prototype.some";
const ADDITIONS: [(&str, &str, u64); 4] = [
    (GETTER, "get [Symbol.species]", 0x0000_0000_0000_0000),
    (EVERY, "every", 0x3ff0_0000_0000_0000),
    (FILTER, "filter", 0x3ff0_0000_0000_0000),
    (SOME, "some", 0x3ff0_0000_0000_0000),
];

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn v21_id(name: &str) -> Result<Id, &'static str> {
    new::intrinsic(name).ok_or("specgraph assertion")
}

fn species() -> Result<new::SymbolId, &'static str> {
    new::symbol("species").ok_or("specgraph assertion")
}

fn iterator() -> Result<new::SymbolId, &'static str> {
    new::symbol("iterator").ok_or("specgraph assertion")
}

fn edge(id: Option<old::Id>) -> Option<Id> {
    id.map(Id::from_v20)
}

fn value(value: old::Value) -> Value {
    match value {
        old::Value::Undefined => Value::Undefined,
        old::Value::NumberBits(bits) => Value::NumberBits(bits),
        old::Value::String(text) => Value::String(text),
        old::Value::Object(id) => Value::Object(Id::from_v20(id)),
        old::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn property(row: &old::OwnProperty) -> OwnProperty {
    let property = match row.property {
        old::Property::Data {
            value: data,
            writable,
        } => Property::Data {
            value: value(data),
            writable,
        },
        old::Property::Accessor { get, set } => Property::Accessor {
            get: edge(get),
            set: edge(set),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

fn data(key: &'static str, value: Value) -> OwnProperty {
    OwnProperty {
        key: Key::String(key),
        property: Property::Data {
            value,
            writable: false,
        },
        enumerable: false,
        configurable: false,
    }
}

fn own_model(id: Id, key: Key) -> Option<&'static OwnProperty> {
    new::object(id).own.iter().find(|row| row.key == key)
}

fn next(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

// check: INTRINSIC-ARRCB-ID-1
#[test]
fn advertises_the_locked_profile() -> Result<(), &'static str> {
    verdict(new::PROFILE == "locked-realm-bootstrap-v21")
}

// check: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
#[test]
fn entire_identity_order_is_the_byte_sorted_merge() -> Result<(), &'static str> {
    let previous = old::objects();
    let mut expected: Vec<_> = previous.iter().map(|id| id.name()).collect();
    expected.extend(ADDITIONS.map(|(name, _, _)| name));
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let actual: Vec<_> = new::objects().iter().map(|id| id.name()).collect();
    verdict(previous.len() == 212 && actual.len() == 216 && actual == expected)
}

// check: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-SHAPE-1
#[test]
fn array_through_array_buffer_has_the_specified_sequence() -> Result<(), &'static str> {
    let expected = [
        ARRAY,
        GETTER,
        "Array.isArray",
        PROTOTYPE,
        "Array.prototype.entries",
        EVERY,
        FILTER,
        "Array.prototype.forEach",
        "Array.prototype.join",
        "Array.prototype.keys",
        "Array.prototype.map",
        "Array.prototype.pop",
        "Array.prototype.push",
        SOME,
        "Array.prototype.values",
        "ArrayBuffer",
    ];
    let observed: Vec<_> = new::objects().iter().map(|id| id.name()).collect();
    let ordinal = old::objects()
        .iter()
        .position(|id| id.name() == ARRAY)
        .ok_or("predecessor missing Array")?;
    verdict(observed.get(ordinal..ordinal + expected.len()) == Some(expected.as_slice()))
}

// check: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
#[test]
fn lift_and_projection_identify_every_enumerated_record() -> Result<(), &'static str> {
    let actual = new::objects();
    for &previous in old::objects() {
        let lifted = Id::from_v20(previous);
        verdict(lifted.as_v20() == Some(previous) && lifted.name() == previous.name())?;
        verdict(actual.iter().filter(|&&id| id == lifted).count() == 1)?;
    }
    for &id in actual {
        match id.as_v20() {
            Some(previous) => {
                verdict(!ADDITIONS.iter().any(|entry| entry.0 == id.name()))?;
                verdict(
                    old::intrinsic(id.name()) == Some(previous) && Id::from_v20(previous) == id,
                )?;
            }
            None => verdict(ADDITIONS.iter().any(|entry| entry.0 == id.name()))?,
        }
    }
    for (canonical, _, _) in ADDITIONS {
        verdict(v21_id(canonical)?.as_v20().is_none())?;
        verdict(old::intrinsic(canonical).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
#[test]
fn canonical_lookup_matches_every_enumerated_identity() -> Result<(), &'static str> {
    for &id in new::objects() {
        verdict(new::intrinsic(id.name()) == Some(id))?;
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1
#[test]
fn every_retained_object_preserves_roles_slots_and_prototype() -> Result<(), &'static str> {
    for &previous in old::objects() {
        let old_row = old::object(previous);
        let id = Id::from_v20(previous);
        let row = new::object(id);
        verdict(row.prototype == edge(old_row.prototype))?;
        verdict(row.call == old_row.call && row.construct == old_row.construct)?;
        verdict(row.extensible == old_row.extensible)?;
        verdict(new::scalar_slot(id) == old::scalar_slot(previous))?;
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1
#[test]
fn every_retained_descriptor_preserves_flags_edges_and_order() -> Result<(), &'static str> {
    let species_key = Key::Symbol(species()?);
    for &previous in old::objects() {
        let original = old::object(previous);
        let current = new::object(Id::from_v20(previous));
        let expected: Vec<_> = original.own.iter().map(property).collect();
        let unchanged: Vec<_> = current
            .own
            .iter()
            .copied()
            .filter(|row| match previous.name() {
                ARRAY => row.key != species_key,
                PROTOTYPE => !matches!(row.key, Key::String("every" | "filter" | "some")),
                _ => true,
            })
            .collect();
        verdict(unchanged == expected)?;
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1
#[test]
fn every_reference_edge_is_resolved_in_the_published_graph() -> Result<(), &'static str> {
    let universe = new::objects();
    let resolves = |id: Id| universe.contains(&id) && new::intrinsic(id.name()) == Some(id);
    for &id in universe {
        let row = new::object(id);
        verdict(row.prototype.is_none_or(resolves))?;
        for own in row.own {
            match own.property {
                Property::Data {
                    value: Value::Object(target),
                    ..
                } => verdict(resolves(target))?,
                Property::Accessor { get, set } => {
                    verdict(get.is_none_or(resolves) && set.is_none_or(resolves))?;
                }
                Property::Data { .. } => {}
            }
        }
    }
    for global in new::initial_globals() {
        if let GlobalValue::Static(Value::Object(target)) = global.value {
            verdict(resolves(target))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
#[test]
fn globals_preserve_order_recipes_flags_and_lifted_references() -> Result<(), &'static str> {
    let before = old::initial_globals();
    let after = new::initial_globals();
    verdict(before.len() == 30 && after.len() == 30)?;
    for (a, b) in before.iter().zip(after) {
        let expected = match a.value {
            old::GlobalValue::Static(v) => GlobalValue::Static(value(v)),
            old::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            old::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        verdict(a.name == b.name && b.value == expected)?;
        verdict(
            (a.writable, a.enumerable, a.configurable)
                == (b.writable, b.enumerable, b.configurable),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-API-1
#[test]
fn symbol_registry_preserves_each_identity_and_exact_spelling() -> Result<(), &'static str> {
    let before = old::symbols();
    verdict(before.len() == 13 && new::symbols() == before)?;
    for &id in before {
        let name = id.name();
        verdict(new::symbol(name) == Some(id))?;
        for query in [
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            format!("Symbol.{name}"),
            format!("{name} "),
            name.to_ascii_uppercase(),
        ] {
            verdict(new::symbol(&query) == old::symbol(&query))?;
        }
    }
    verdict(Some(species()?) == old::symbol("species"))
}

// check: INTRINSIC-ARRCB-SHAPE-1
#[test]
fn addition_rows_have_exact_frozen_callable_metadata() -> Result<(), &'static str> {
    let prototype = v21_id("Function.prototype")?;
    for (canonical, own_name, length) in ADDITIONS {
        let id = v21_id(canonical)?;
        let row = new::object(id);
        verdict(row.prototype == Some(prototype))?;
        verdict(row.call == Dispatch::Native && row.construct == Dispatch::Absent)?;
        verdict(!row.extensible && new::scalar_slot(id).is_none())?;
        verdict(
            row.own
                == [
                    data("length", Value::NumberBits(length)),
                    data("name", Value::String(own_name)),
                ],
        )?;
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-SHAPE-1
#[test]
fn array_owns_the_species_getter_as_an_accessor_without_setter() -> Result<(), &'static str> {
    let array = v21_id(ARRAY)?;
    let symbol = species()?;
    let expected_keys = [
        Key::String("length"),
        Key::String("name"),
        Key::String("prototype"),
        Key::String("isArray"),
        Key::Symbol(symbol),
    ];
    let expected = OwnProperty {
        key: Key::Symbol(symbol),
        enumerable: false,
        configurable: false,
        property: Property::Accessor {
            get: Some(v21_id(GETTER)?),
            set: None,
        },
    };
    let rows = new::object(array).own;
    verdict(rows.iter().map(|row| row.key).eq(expected_keys))?;
    verdict(rows.last() == Some(&expected))?;
    verdict(new::own_symbol(array, symbol) == Some(&expected))
}

// check: INTRINSIC-ARRCB-SHAPE-1
#[test]
fn array_prototype_preserves_callback_order_and_iterator_alias() -> Result<(), &'static str> {
    let owner = v21_id(PROTOTYPE)?;
    let iter = iterator()?;
    let keys = [
        Key::String("length"),
        Key::String("constructor"),
        Key::String("entries"),
        Key::String("every"),
        Key::String("filter"),
        Key::String("forEach"),
        Key::String("join"),
        Key::String("keys"),
        Key::String("map"),
        Key::String("pop"),
        Key::String("push"),
        Key::String("some"),
        Key::String("values"),
        Key::Symbol(iter),
    ];
    verdict(new::object(owner).own.iter().map(|row| row.key).eq(keys))?;
    for (name, canonical) in [("every", EVERY), ("filter", FILTER), ("some", SOME)] {
        let expected = data(name, Value::Object(v21_id(canonical)?));
        verdict(own_model(owner, expected.key) == Some(&expected))?;
        verdict(new::own_string(owner, &utf16(name)) == Some(&expected))?;
    }
    let alias = new::own_symbol(owner, iter).ok_or("specgraph assertion")?;
    let values = v21_id("Array.prototype.values")?;
    verdict(
        alias.property
            == Property::Data {
                value: Value::Object(values),
                writable: false,
            },
    )
}

// check: INTRINSIC-ARRCB-API-1
#[test]
fn own_queries_match_rows_for_every_owner_and_registered_key() -> Result<(), &'static str> {
    let mut string_keys: Vec<_> = new::objects()
        .iter()
        .flat_map(|&id| {
            new::object(id).own.iter().filter_map(|row| match row.key {
                Key::String(name) => Some(name),
                Key::Symbol(_) => None,
            })
        })
        .collect();
    string_keys.sort_unstable();
    string_keys.dedup();
    let queries: Vec<_> = string_keys
        .iter()
        .map(|key| (Key::String(key), utf16(key)))
        .collect();
    for &id in new::objects() {
        for (key, units) in &queries {
            verdict(new::own_string(id, units) == own_model(id, *key))?;
        }
        for &symbol in old::symbols() {
            verdict(new::own_symbol(id, symbol) == own_model(id, Key::Symbol(symbol)))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-SHAPE-1, INTRINSIC-ARRCB-API-1
#[test]
fn own_queries_reject_reflective_and_inherited_spellings() -> Result<(), &'static str> {
    let array = v21_id(ARRAY)?;
    let prototype = v21_id(PROTOTYPE)?;
    let species = species()?;
    let iterator = iterator()?;
    verdict(
        new::own_symbol(array, species).is_some() && new::own_symbol(prototype, species).is_none(),
    )?;
    verdict(
        new::own_symbol(prototype, iterator).is_some()
            && new::own_symbol(array, iterator).is_none(),
    )?;
    for spelling in [
        "species",
        "Symbol.species",
        "[Symbol.species]",
        "@@species",
        "[@@species]",
        "get [Symbol.species]",
        GETTER,
    ] {
        verdict(new::own_string(array, &utf16(spelling)).is_none())?;
    }
    for (name, owner) in [
        ("every", array),
        ("filter", array),
        ("some", array),
        ("isArray", prototype),
        ("call", v21_id(GETTER)?),
    ] {
        verdict(new::own_string(owner, &utf16(name)).is_none())?;
    }
    for alias in [
        "get [Symbol.species]",
        "Array[Symbol.species]",
        "Array[@@species]",
        "Array.get [Symbol.species]",
        "Array.prototype[@@iterator]",
    ] {
        verdict(new::intrinsic(alias).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-API-1
#[test]
fn canonical_queries_use_exact_utf8_across_deterministic_mutations() -> Result<(), &'static str> {
    let mut expected = std::collections::BTreeMap::new();
    for &previous in old::objects() {
        expected.insert(previous.name(), Id::from_v20(previous));
    }
    for (name, _, _) in ADDITIONS {
        expected.insert(name, v21_id(name)?);
    }
    let mut state = 0xa883_2b15;
    for &name in expected.keys() {
        let mut variants = vec![
            String::new(),
            format!("x{name}"),
            format!("{name}x"),
            name.to_ascii_lowercase(),
            name.to_ascii_uppercase(),
            format!("{name}\0"),
            format!("\0{name}"),
            format!("\u{feff}{name}"),
            format!("{name}\u{feff}"),
            format!(" {name} "),
        ];
        let offset = (next(&mut state) as usize) % name.len();
        // Canonical names are currently ASCII. Filtering to character boundaries keeps
        // this query generator valid for any names admitted by the predecessor API.
        if name.is_char_boundary(offset) {
            variants.push(name[..offset].to_owned());
            variants.push(name[offset..].to_owned());
            let mut insert = name.to_owned();
            insert.insert(offset, 'é');
            variants.push(insert);
        }
        for query in variants {
            verdict(new::intrinsic(&query) == expected.get(query.as_str()).copied())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-API-1
#[test]
fn utf16_own_queries_compare_units_without_coercion_or_repair() -> Result<(), &'static str> {
    let mut state = 0xdeca_fbad;
    for &id in new::objects() {
        let row = new::object(id);
        let expected = |query: &[u16]| {
            row.own.iter().find(|entry| match entry.key {
                Key::String(name) => name.encode_utf16().eq(query.iter().copied()),
                Key::Symbol(_) => false,
            })
        };
        for entry in row.own {
            if let Key::String(name) = entry.key {
                let exact = utf16(name);
                let mut queries =
                    vec![exact.clone(), utf16(&name.to_ascii_uppercase()), Vec::new()];
                if !exact.is_empty() {
                    let offset = (next(&mut state) as usize) % exact.len();
                    queries.extend([exact[..offset].to_vec(), exact[offset..].to_vec()]);
                }
                for unit in [0, 0xfeff, 0xd800, 0xdc00, 0xfffd, 0x20] {
                    let mut left = vec![unit];
                    left.extend(&exact);
                    let mut right = exact.clone();
                    right.push(unit);
                    queries.extend([left, right]);
                }
                for query in queries {
                    verdict(new::own_string(id, &query) == expected(&query))?;
                }
            }
        }
        for _ in 0..16 {
            let size = next(&mut state) % 8;
            let query: Vec<_> = (0..size).map(|_| next(&mut state) as u16).collect();
            verdict(new::own_string(id, &query) == expected(&query))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1
#[test]
fn protected_queries_preserve_names_and_utf16_boundaries() -> Result<(), &'static str> {
    let names = old::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain([
            "eval",
            "Function",
            ARRAY,
            PROTOTYPE,
            GETTER,
            EVERY,
            FILTER,
            SOME,
            "every",
            "filter",
            "some",
            "map",
            "forEach",
            "species",
            "Symbol.species",
            "get [Symbol.species]",
            "",
            "constructor",
            "prototype",
        ]);
    for name in names {
        let exact = utf16(name);
        let mut queries = vec![
            exact.clone(),
            utf16(&name.to_ascii_lowercase()),
            utf16(&name.to_ascii_uppercase()),
        ];
        for unit in [0, 0xfeff, 0xd800, 0xdc00, 0xfffd, 0x20] {
            let mut left = vec![unit];
            left.extend(&exact);
            let mut right = exact.clone();
            right.push(unit);
            queries.extend([left, right]);
        }
        for query in queries {
            verdict(new::is_protected(&query) == old::is_protected(&query))?;
        }
    }
    let mut state = 0x6417_b3f5;
    for first in 0..=u16::MAX {
        let query = [first, next(&mut state) as u16];
        verdict(new::is_protected(&query) == old::is_protected(&query))?;
    }
    Ok(())
}
