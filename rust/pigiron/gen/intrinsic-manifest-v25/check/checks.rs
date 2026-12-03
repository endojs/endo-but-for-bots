#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v24 as v24;
use pigiron_intrinsic_manifest_v25 as v25;
use std::collections::HashSet;
use v25::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};

const ARRAY: &str = "Array.prototype";
const TYPED: &str = "TypedArray.prototype";
const UINT8: &str = "Uint8Array.prototype";
const ARRAY_STRING: &str = "Array.prototype.toString";
const TYPED_JOIN: &str = "TypedArray.prototype.join";
const NONCANONICAL_ALIAS: &str = "TypedArray.prototype.toString";
const OWNER_EDGES: [(&str, &str, &str, &str); 3] = [
    (ARRAY, "toString", "values", ARRAY_STRING),
    (TYPED, "join", "keys", TYPED_JOIN),
    (TYPED, "toString", "values", ARRAY_STRING),
];

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    satisfied.then_some(()).ok_or("specgraph assertion")
}

fn known(name: &str) -> Result<Id, &'static str> {
    v25::intrinsic(name).ok_or("specgraph assertion")
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn frozen(name: &'static str, value: Value) -> OwnProperty {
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

fn matches_old_value(new: Value, old: v24::Value) -> bool {
    match (new, old) {
        (Value::Undefined, v24::Value::Undefined) => true,
        (Value::NumberBits(new), v24::Value::NumberBits(old)) => new == old,
        (Value::String(new), v24::Value::String(old)) => new == old,
        (Value::Object(new), v24::Value::Object(old)) => {
            new.as_v24() == Some(old) && new == Id::from_v24(old)
        }
        (Value::Symbol(new), v24::Value::Symbol(old)) => new == old,
        _ => false,
    }
}

fn matches_old_edge(new: Option<Id>, old: Option<v24::Id>) -> bool {
    new == old.map(Id::from_v24) && new.map(Id::as_v24) == old.map(Some)
}

fn matches_old_descriptor(new: &OwnProperty, old: &v24::OwnProperty) -> bool {
    new.key == old.key
        && new.enumerable == old.enumerable
        && new.configurable == old.configurable
        && match (new.property, old.property) {
            (
                Property::Data {
                    value: new,
                    writable: new_writable,
                },
                v24::Property::Data {
                    value: old,
                    writable: old_writable,
                },
            ) => new_writable == old_writable && matches_old_value(new, old),
            (
                Property::Accessor {
                    get: new_get,
                    set: new_set,
                },
                v24::Property::Accessor {
                    get: old_get,
                    set: old_set,
                },
            ) => matches_old_edge(new_get, old_get) && matches_old_edge(new_set, old_set),
            _ => false,
        }
}

fn lookup(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(name) => v25::own_string(id, &utf16(name)),
        Key::Symbol(symbol) => v25::own_symbol(id, symbol),
    }
}

// check: INTRINSIC-ARRAY-STRING-ID-1, INTRINSIC-ARRAY-STRING-LIFT-1
#[test]
fn exact_canonical_universe_and_inverse_lifts() -> Result<(), &'static str> {
    verdict(v25::PROFILE == "locked-realm-bootstrap-v25")?;
    let old_names: Vec<_> = v24::objects().iter().map(|id| id.name()).collect();
    verdict(old_names.len() == 220)?;
    let mut expected_names = old_names;
    expected_names.extend([ARRAY_STRING, TYPED_JOIN]);
    expected_names.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));

    let objects = v25::objects();
    verdict(objects.len() == 222)?;
    let mut unique = HashSet::new();
    for (&id, expected) in objects.iter().zip(expected_names) {
        verdict(unique.insert(id) && id.name() == expected)?;
        verdict(v25::intrinsic(expected) == Some(id))?;
        if let Some(old) = v24::intrinsic(expected) {
            verdict(Id::from_v24(old) == id && id.as_v24() == Some(old))?;
        } else {
            verdict([ARRAY_STRING, TYPED_JOIN].contains(&expected) && id.as_v24().is_none())?;
        }
    }
    for (name, next) in [
        (ARRAY_STRING, "Array.prototype.values"),
        (TYPED_JOIN, "TypedArray.prototype.keys"),
    ] {
        verdict(
            objects
                .windows(2)
                .any(|pair| pair[0].name() == name && pair[1].name() == next),
        )?;
    }
    verdict(v24::intrinsic(ARRAY_STRING).is_none() && v24::intrinsic(TYPED_JOIN).is_none())?;
    verdict(v25::intrinsic(NONCANONICAL_ALIAS).is_none())
}

// check: INTRINSIC-ARRAY-STRING-LIFT-1, INTRINSIC-ARRAY-STRING-ALIAS-1
#[test]
fn every_lifted_object_and_edge_matches_its_predecessor() -> Result<(), &'static str> {
    for &old_id in v24::objects() {
        let old = v24::object(old_id);
        let id = Id::from_v24(old_id);
        let new = v25::object(id);
        verdict(
            matches_old_edge(new.prototype, old.prototype)
                && new.call == old.call
                && new.construct == old.construct
                && new.extensible == old.extensible
                && v25::scalar_slot(id) == v24::scalar_slot(old_id),
        )?;

        let mut expected_keys: Vec<_> = old.own.iter().map(|edge| edge.key).collect();
        for (owner, key, before, _) in OWNER_EDGES {
            if old_id.name() == owner {
                let position = expected_keys
                    .iter()
                    .position(|entry| *entry == Key::String(before))
                    .ok_or("v24 expected owner key missing")?;
                expected_keys.insert(position, Key::String(key));
            }
        }
        verdict(new.own.iter().map(|edge| edge.key).eq(expected_keys))?;
        for old_edge in old.own {
            let new_edge = lookup(id, old_edge.key).ok_or("specgraph assertion")?;
            verdict(matches_old_descriptor(new_edge, old_edge))?;
            verdict(new.own.iter().any(|listed| listed == new_edge))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRAY-STRING-SHAPE-1
#[test]
fn new_callables_have_complete_frozen_metadata() -> Result<(), &'static str> {
    for (canonical, length_bits, name) in [
        (ARRAY_STRING, 0x0000_0000_0000_0000, "toString"),
        (TYPED_JOIN, 0x3ff0_0000_0000_0000, "join"),
    ] {
        let id = known(canonical)?;
        let object = v25::object(id);
        verdict(
            object.prototype == Some(known("Function.prototype")?)
                && object.call == Dispatch::Native
                && object.construct == Dispatch::Absent
                && !object.extensible
                && v25::scalar_slot(id).is_none(),
        )?;
        verdict(
            object.own
                == [
                    frozen("length", Value::NumberBits(length_bits)),
                    frozen("name", Value::String(name)),
                ],
        )?;
    }
    Ok(())
}

// check: INTRINSIC-ARRAY-STRING-ALIAS-1, INTRINSIC-ARRAY-STRING-QUERY-1
#[test]
fn owners_have_exact_frozen_edges_and_alias_identity() -> Result<(), &'static str> {
    let array_string = known(ARRAY_STRING)?;
    let typed_join = known(TYPED_JOIN)?;
    verdict(array_string != typed_join)?;
    for (owner, key, before, target) in OWNER_EDGES {
        let id = known(owner)?;
        let descriptor = v25::own_string(id, &utf16(key)).ok_or("specgraph assertion")?;
        verdict(!descriptor.enumerable && !descriptor.configurable)?;
        verdict(matches!(
            descriptor.property,
            Property::Data {
                writable: false,
                ..
            }
        ))?;
        verdict(matches!(
            descriptor.property,
            Property::Data { value: Value::Object(actual), .. } if actual == known(target)?
        ))?;
        verdict(
            v25::object(id)
                .own
                .windows(2)
                .any(|pair| pair[0] == *descriptor && pair[1].key == Key::String(before)),
        )?;
        let old_owner = v24::intrinsic(owner).ok_or("v24 expected owner missing")?;
        verdict(v24::own_string(old_owner, &utf16(key)).is_none())?;
    }
    verdict(v25::intrinsic(NONCANONICAL_ALIAS).is_none())?;
    let uint8 = known(UINT8)?;
    verdict(v25::object(uint8).prototype == Some(known(TYPED)?))?;
    for key in ["join", "toString"] {
        verdict(v25::own_string(uint8, &utf16(key)).is_none())?;
    }
    Ok(())
}

fn spellings(text: &str) -> Vec<String> {
    let mut variants = vec![
        text.to_ascii_lowercase(),
        text.to_ascii_uppercase(),
        format!("_{text}"),
        format!("{text}_"),
        format!("\0{text}"),
        format!("{text}\0"),
        format!("\u{feff}{text}"),
        format!("{text}\u{feff}"),
        format!("{text}\u{10000}"),
    ];
    if let Some((last, _)) = text.char_indices().next_back() {
        variants.push(text[..last].to_owned());
    }
    if let Some((next, _)) = text.char_indices().nth(1) {
        variants.push(text[next..].to_owned());
    }
    variants
}

fn string_codes(text: &str) -> Vec<Vec<u16>> {
    let mut variants: Vec<_> = spellings(text)
        .iter()
        .map(|variant| utf16(variant))
        .collect();
    variants.push(utf16(text));
    for unit in [0x0100, 0xd800, 0xdfff, 0xfeff, 0xffff] {
        let mut key = utf16(text);
        key.push(unit);
        variants.push(key);
        let mut key = vec![unit];
        key.extend(text.encode_utf16());
        variants.push(key);
    }
    variants
}

// check: INTRINSIC-ARRAY-STRING-QUERY-1
#[test]
fn lookups_match_only_exact_names_and_own_key_units() -> Result<(), &'static str> {
    verdict(v25::intrinsic("").is_none())?;
    for &id in v25::objects() {
        for variant in spellings(id.name()) {
            let expected = v25::objects()
                .iter()
                .copied()
                .find(|entry| entry.name() == variant);
            verdict(v25::intrinsic(&variant) == expected)?;
        }

        let own = v25::object(id).own;
        verdict(v25::own_string(id, &[]).is_none())?;
        for descriptor in own {
            if let Key::String(name) = descriptor.key {
                for variant in string_codes(name) {
                    let expected = own.iter().find(|edge| {
                        matches!(edge.key, Key::String(key) if key.encode_utf16().eq(variant.iter().copied()))
                    });
                    verdict(v25::own_string(id, &variant) == expected)?;
                }
            }
        }
        for &symbol in v24::symbols() {
            let expected = own.iter().find(|edge| edge.key == Key::Symbol(symbol));
            verdict(v25::own_symbol(id, symbol) == expected)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRAY-STRING-GLOBALS-1, INTRINSIC-ARRAY-STRING-SHAPE-1
#[test]
fn all_global_recipes_and_symbol_identities_are_retained() -> Result<(), &'static str> {
    let (new, old) = (v25::initial_globals(), v24::initial_globals());
    verdict(new.len() == 30 && old.len() == 30)?;
    for (new, old) in new.iter().zip(old) {
        verdict(
            new.name == old.name
                && new.writable == old.writable
                && new.enumerable == old.enumerable
                && new.configurable == old.configurable,
        )?;
        verdict(match (new.value, old.value) {
            (GlobalValue::Static(new), v24::GlobalValue::Static(old)) => {
                matches_old_value(new, old)
            }
            (GlobalValue::CompartmentGlobal, v24::GlobalValue::CompartmentGlobal)
            | (GlobalValue::CompartmentConstructor, v24::GlobalValue::CompartmentConstructor) => {
                true
            }
            _ => false,
        })?;
    }

    verdict(v25::symbols().len() == 13 && v25::symbols() == v24::symbols())?;
    verdict(v25::symbol("").is_none())?;
    for &symbol in v24::symbols() {
        verdict(v25::symbol(symbol.name()) == Some(symbol))?;
        for variant in spellings(symbol.name()) {
            verdict(v25::symbol(&variant) == v24::symbol(&variant))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRAY-STRING-GLOBALS-1
#[test]
fn protected_names_match_utf16_corpus() -> Result<(), &'static str> {
    let preserved = |key: &[u16]| v25::is_protected(key) == v24::is_protected(key);
    verdict(preserved(&[]))?;
    for &unit in &[
        0, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000, 0xfeff, 0xffff,
    ] {
        verdict(preserved(&[unit]))?;
        verdict(preserved(&[unit, unit]))?;
    }
    for name in v24::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain(v24::objects().iter().map(|id| id.name()))
        .chain([
            ARRAY_STRING,
            TYPED_JOIN,
            NONCANONICAL_ALIAS,
            "join",
            "toString",
            "__proto__",
        ])
    {
        for query in string_codes(name) {
            verdict(preserved(&query))?;
        }
        let mut query = utf16(name);
        for index in 0..query.len() {
            let original = query[index];
            for replacement in [0, u16::from(b'A'), u16::from(b'a'), 0xd800, 0xdfff, 0xfeff] {
                query[index] = replacement;
                verdict(preserved(&query))?;
            }
            query[index] = original;
        }
    }
    let mut state = 0x1729_baf5_u32;
    for length in 0..32 {
        for _ in 0..32 {
            let query: Vec<_> = (0..length)
                .map(|_| {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (state >> 16) as u16
                })
                .collect();
            verdict(preserved(&query))?;
        }
    }
    Ok(())
}
