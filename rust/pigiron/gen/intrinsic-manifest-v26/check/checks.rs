#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v25 as v25;
use pigiron_intrinsic_manifest_v26 as v26;
use std::collections::HashSet;
use v26::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};

const BIGINT_NAMES: [&str; 7] = [
    "BigInt",
    "BigInt.asIntN",
    "BigInt.asUintN",
    "BigInt.prototype",
    "BigInt.prototype.toLocaleString",
    "BigInt.prototype.toString",
    "BigInt.prototype.valueOf",
];
const ARRAY_STRING: &str = "Array.prototype.toString";
const NONCANONICAL_ALIAS: &str = "TypedArray.prototype.toString";

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    satisfied.then_some(()).ok_or("specgraph assertion")
}

fn known(name: &str) -> Result<Id, &'static str> {
    v26::intrinsic(name).ok_or("specgraph assertion")
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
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

fn matches_old_value(new: Value, old: v25::Value) -> bool {
    match (new, old) {
        (Value::Undefined, v25::Value::Undefined) => true,
        (Value::NumberBits(new), v25::Value::NumberBits(old)) => new == old,
        (Value::String(new), v25::Value::String(old)) => new == old,
        (Value::Object(new), v25::Value::Object(old)) => {
            new.as_v25() == Some(old) && new == Id::from_v25(old)
        }
        (Value::Symbol(new), v25::Value::Symbol(old)) => new == old,
        _ => false,
    }
}

fn matches_old_edge(new: Option<Id>, old: Option<v25::Id>) -> bool {
    new == old.map(Id::from_v25) && new.map(Id::as_v25) == old.map(Some)
}

fn matches_old_descriptor(new: &OwnProperty, old: &v25::OwnProperty) -> bool {
    new.key == old.key
        && new.enumerable == old.enumerable
        && new.configurable == old.configurable
        && match (new.property, old.property) {
            (
                Property::Data {
                    value: new,
                    writable: new_writable,
                },
                v25::Property::Data {
                    value: old,
                    writable: old_writable,
                },
            ) => new_writable == old_writable && matches_old_value(new, old),
            (
                Property::Accessor {
                    get: new_get,
                    set: new_set,
                },
                v25::Property::Accessor {
                    get: old_get,
                    set: old_set,
                },
            ) => matches_old_edge(new_get, old_get) && matches_old_edge(new_set, old_set),
            _ => false,
        }
}

fn lookup(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(name) => v26::own_string(id, &utf16(name)),
        Key::Symbol(symbol) => v26::own_symbol(id, symbol),
    }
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
    let middle = text
        .char_indices()
        .nth(text.chars().count() / 2)
        .map_or(0, |(index, _)| index);
    for insertion in ["\0", "\u{feff}"] {
        variants.push(format!("{}{insertion}{}", &text[..middle], &text[middle..]));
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
        let mut key = utf16(text);
        key.insert(key.len() / 2, unit);
        variants.push(key);
    }
    variants
}

// check: INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-LIFT-1
#[test]
fn exact_canonical_universe_and_inverse_lifts() -> Result<(), &'static str> {
    verdict(v26::PROFILE == "locked-realm-bootstrap-v26")?;
    let old_ids = v25::objects();
    verdict(old_ids.len() == 222)?;
    let mut expected: Vec<_> = old_ids.iter().map(|id| id.name()).collect();
    expected.extend(BIGINT_NAMES);
    expected.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));

    let objects = v26::objects();
    verdict(objects.len() == 229)?;
    verdict(objects.iter().map(|id| id.name()).eq(expected))?;
    let names = BIGINT_NAMES.into_iter().chain(["Boolean"]);
    verdict(
        objects
            .windows(8)
            .any(|block| block.iter().map(|id| id.name()).eq(names.clone())),
    )?;
    let distinct: HashSet<_> = objects.iter().copied().collect();
    verdict(distinct.len() == objects.len())?;

    for &id in objects {
        verdict(v26::intrinsic(id.name()) == Some(id))?;
    }
    for &old in old_ids {
        let id = Id::from_v25(old);
        verdict(id.as_v25() == Some(old) && id.name() == old.name())?;
        verdict(v26::intrinsic(old.name()) == Some(id))?;
    }
    for name in BIGINT_NAMES {
        verdict(v25::intrinsic(name).is_none() && known(name)?.as_v25().is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-BIGINT-OBJECT-LIFT-1, INTRINSIC-BIGINT-OBJECT-QUERY-1
#[test]
fn every_lifted_object_and_edge_matches_its_predecessor() -> Result<(), &'static str> {
    for &old_id in v25::objects() {
        let old = v25::object(old_id);
        let id = Id::from_v25(old_id);
        let new = v26::object(id);
        verdict(
            matches_old_edge(new.prototype, old.prototype)
                && new.call == old.call
                && new.construct == old.construct
                && new.extensible == old.extensible
                && v26::scalar_slot(id) == v25::scalar_slot(old_id)
                && new.own.len() == old.own.len(),
        )?;
        for (new_edge, old_edge) in new.own.iter().zip(old.own) {
            verdict(matches_old_descriptor(new_edge, old_edge))?;
            verdict(lookup(id, old_edge.key) == Some(new_edge))?;
        }
    }

    let expected = frozen(Key::String("toString"), Value::Object(known(ARRAY_STRING)?));
    for owner in ["Array.prototype", "TypedArray.prototype"] {
        verdict(v26::own_string(known(owner)?, &utf16("toString")) == Some(&expected))?;
    }
    verdict(v26::intrinsic(NONCANONICAL_ALIAS).is_none())
}

fn data(name: &'static str, value: Value) -> OwnProperty {
    frozen(Key::String(name), value)
}

// check: INTRINSIC-BIGINT-OBJECT-SHAPE-1, INTRINSIC-BIGINT-OBJECT-QUERY-1
#[test]
fn bigint_owners_have_the_complete_ordered_frozen_rows() -> Result<(), &'static str> {
    let constructor = known("BigInt")?;
    let prototype = known("BigInt.prototype")?;
    let to_string_tag = v25::symbol("toStringTag").ok_or("v25 missing toStringTag")?;
    let locale_string = known("BigInt.prototype.toLocaleString")?;
    let to_string = known("BigInt.prototype.toString")?;
    verdict(locale_string != to_string)?;
    let rows: [(Id, &[OwnProperty]); 2] = [
        (
            constructor,
            &[
                data("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
                data("name", Value::String("BigInt")),
                data("prototype", Value::Object(prototype)),
                data("asUintN", Value::Object(known("BigInt.asUintN")?)),
                data("asIntN", Value::Object(known("BigInt.asIntN")?)),
            ],
        ),
        (
            prototype,
            &[
                data("constructor", Value::Object(constructor)),
                data("toLocaleString", Value::Object(locale_string)),
                data("toString", Value::Object(to_string)),
                data("valueOf", Value::Object(known("BigInt.prototype.valueOf")?)),
                frozen(Key::Symbol(to_string_tag), Value::String("BigInt")),
            ],
        ),
    ];
    for (id, descriptors) in rows {
        verdict(v26::object(id).own == descriptors)?;
        for descriptor in descriptors {
            verdict(lookup(id, descriptor.key) == Some(descriptor))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-BIGINT-OBJECT-SHAPE-1
#[test]
fn each_bigint_method_has_exact_length_and_name() -> Result<(), &'static str> {
    for (canonical, length_bits, name) in [
        ("BigInt.asIntN", 0x4000_0000_0000_0000, "asIntN"),
        ("BigInt.asUintN", 0x4000_0000_0000_0000, "asUintN"),
        (
            "BigInt.prototype.toLocaleString",
            0x0000_0000_0000_0000,
            "toLocaleString",
        ),
        (
            "BigInt.prototype.toString",
            0x0000_0000_0000_0000,
            "toString",
        ),
        ("BigInt.prototype.valueOf", 0x0000_0000_0000_0000, "valueOf"),
    ] {
        let id = known(canonical)?;
        let descriptors = [
            data("length", Value::NumberBits(length_bits)),
            data("name", Value::String(name)),
        ];
        verdict(v26::object(id).own == descriptors)?;
        for descriptor in &descriptors {
            verdict(lookup(id, descriptor.key) == Some(descriptor))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-BIGINT-OBJECT-SHAPE-1
#[test]
fn bigint_objects_have_exact_prototypes_dispatch_and_slots() -> Result<(), &'static str> {
    let function_prototype = known("Function.prototype")?;
    let object_prototype = known("Object.prototype")?;
    for name in BIGINT_NAMES {
        let id = known(name)?;
        let object = v26::object(id);
        let (parent, call, construct) = match name {
            "BigInt" => (
                function_prototype,
                Dispatch::Native,
                Dispatch::ThrowTypeError,
            ),
            "BigInt.prototype" => (object_prototype, Dispatch::Absent, Dispatch::Absent),
            _ => (function_prototype, Dispatch::Native, Dispatch::Absent),
        };
        verdict(
            object.prototype == Some(parent)
                && object.call == call
                && object.construct == construct,
        )?;
        verdict(!object.extensible && v26::scalar_slot(id).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-BIGINT-OBJECT-GLOBALS-1
#[test]
fn bigint_recipe_is_frozen_and_preserves_every_predecessor_recipe() -> Result<(), &'static str> {
    let old = v25::initial_globals();
    let new = v26::initial_globals();
    verdict(old.len() == 30 && new.len() == 31)?;
    verdict(!old.iter().any(|entry| entry.name == "BigInt"))?;
    let position = old
        .iter()
        .position(|entry| entry.name == "Boolean")
        .ok_or("v25 missing Boolean")?;
    let bigint = new[position];
    verdict(
        bigint
            == v26::Global {
                name: "BigInt",
                value: GlobalValue::Static(Value::Object(known("BigInt")?)),
                writable: false,
                enumerable: false,
                configurable: false,
            },
    )?;
    for (new, old) in new[..position].iter().chain(&new[position + 1..]).zip(old) {
        verdict(
            (new.name, new.writable, new.enumerable, new.configurable)
                == (old.name, old.writable, old.enumerable, old.configurable),
        )?;
        verdict(match (new.value, old.value) {
            (GlobalValue::Static(new), v25::GlobalValue::Static(old)) => {
                matches_old_value(new, old)
            }
            (GlobalValue::CompartmentGlobal, v25::GlobalValue::CompartmentGlobal)
            | (GlobalValue::CompartmentConstructor, v25::GlobalValue::CompartmentConstructor) => {
                true
            }
            _ => false,
        })?;
    }
    Ok(())
}

// check: INTRINSIC-BIGINT-OBJECT-GLOBALS-1, INTRINSIC-BIGINT-OBJECT-QUERY-1
#[test]
fn symbols_preserve_predecessor_identities_and_exact_queries() -> Result<(), &'static str> {
    verdict(v26::symbols().len() == 13 && v26::symbols() == v25::symbols())?;
    verdict(v26::symbol("").is_none() && v26::symbol("Symbol.toStringTag").is_none())?;
    for &symbol in v25::symbols() {
        verdict(v26::symbol(symbol.name()) == Some(symbol))?;
        for variant in spellings(symbol.name()) {
            verdict(v26::symbol(&variant) == v25::symbol(&variant))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-BIGINT-OBJECT-GLOBALS-1
#[test]
fn protection_only_adds_the_exact_bigint_code_units() -> Result<(), &'static str> {
    let bigint = utf16("BigInt");
    verdict(!v25::is_protected(&bigint) && v26::is_protected(&bigint))?;
    let matches_protection =
        |key: &[u16]| v26::is_protected(key) == (key == bigint || v25::is_protected(key));
    verdict(matches_protection(&[]))?;
    for unit in [
        0, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000, 0xfeff, 0xffff,
    ] {
        verdict(matches_protection(&[unit]) && matches_protection(&[unit, unit]))?;
    }
    for name in v25::initial_globals()
        .iter()
        .map(|entry| entry.name)
        .chain(v25::objects().iter().map(|id| id.name()))
        .chain(BIGINT_NAMES)
        .chain(["__proto__", "constructor", "toStringTag"])
    {
        for query in string_codes(name) {
            verdict(matches_protection(&query))?;
        }
        let mut query = utf16(name);
        for index in 0..query.len() {
            let original = query[index];
            for replacement in [0, u16::from(b'A'), u16::from(b'a'), 0xd800, 0xdfff, 0xfeff] {
                query[index] = replacement;
                verdict(matches_protection(&query))?;
            }
            query[index] = original;
        }
    }
    Ok(())
}

// check: INTRINSIC-BIGINT-OBJECT-QUERY-1
#[test]
fn lookups_match_only_exact_names_and_own_key_units() -> Result<(), &'static str> {
    let objects = v26::objects();
    for unknown in [
        "",
        NONCANONICAL_ALIAS,
        "BigInt.parseInt",
        "BigInt.prototype[Symbol.toStringTag]",
    ] {
        verdict(v26::intrinsic(unknown).is_none())?;
    }
    let constructor = known("BigInt")?;
    let prototype = known("BigInt.prototype")?;
    for (owner, key) in [
        (constructor, "parseInt"),
        (constructor, "apply"),
        (constructor, "call"),
        (prototype, "toStringTag"),
        (prototype, "Symbol.toStringTag"),
        (prototype, "hasOwnProperty"),
        (known("BigInt.asUintN")?, "bind"),
    ] {
        verdict(v26::own_string(owner, &utf16(key)).is_none())?;
    }

    for &id in objects {
        for variant in spellings(id.name()) {
            let expected = objects
                .iter()
                .copied()
                .find(|entry| entry.name() == variant);
            verdict(v26::intrinsic(&variant) == expected)?;
        }
        let own = v26::object(id).own;
        for key in [&[][..], &[0xd800][..], &[0xdfff][..], &[0xdc00, 0xdbff][..]] {
            verdict(v26::own_string(id, key).is_none())?;
        }
        for descriptor in own {
            if let Key::String(name) = descriptor.key {
                for variant in string_codes(name) {
                    let expected = own.iter().find(|edge| {
                        matches!(edge.key, Key::String(key) if key.encode_utf16().eq(variant.iter().copied()))
                    });
                    verdict(v26::own_string(id, &variant) == expected)?;
                }
            }
        }
        for &symbol in v25::symbols() {
            let expected = own.iter().find(|edge| edge.key == Key::Symbol(symbol));
            verdict(v26::own_symbol(id, symbol) == expected)?;
        }
    }
    Ok(())
}
