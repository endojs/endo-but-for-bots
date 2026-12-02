#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest as earlier;
use pigiron_intrinsic_manifest::v2;
use pigiron_intrinsic_manifest_v3 as v3;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use v3::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, SymbolId, Value};

const ADDED: &[&str] = &[
    "Map.prototype.clear",
    "Map.prototype.entries",
    "Map.prototype.forEach",
    "Map.prototype.keys",
    "Map.prototype.values",
    "MapIteratorPrototype",
    "MapIteratorPrototype.next",
];

fn verdict(passed: bool) -> Result<(), &'static str> {
    if passed {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<Id, &'static str> {
    v3::intrinsic(name).ok_or("specgraph assertion")
}

fn symbol(name: &str) -> Result<SymbolId, &'static str> {
    v3::symbol(name).ok_or("specgraph assertion")
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn exact_utf16(name: &str, units: &[u16]) -> bool {
    name.encode_utf16().eq(units.iter().copied())
}

fn hash(id: Id) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

fn bridge_value(value: earlier::Value) -> Value {
    match value {
        earlier::Value::Undefined => Value::Undefined,
        earlier::Value::NumberBits(bits) => Value::NumberBits(bits),
        earlier::Value::String(string) => Value::String(string),
        earlier::Value::Object(id) => Value::Object(Id::from_v2(id)),
        earlier::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn bridge_own(old: &earlier::OwnProperty) -> OwnProperty {
    let property = match old.property {
        earlier::Property::Data { value, writable } => Property::Data {
            value: bridge_value(value),
            writable,
        },
        earlier::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v2),
            set: set.map(Id::from_v2),
        },
    };
    OwnProperty {
        key: old.key,
        enumerable: old.enumerable,
        configurable: old.configurable,
        property,
    }
}

fn model_data(key: Key, value: Value) -> OwnProperty {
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

fn model_method(owner: &str, key: &'static str) -> Result<OwnProperty, &'static str> {
    Ok(model_data(
        Key::String(key),
        Value::Object(id(&format!("{owner}.{key}"))?),
    ))
}

fn descriptor_object(descriptor: Option<&OwnProperty>) -> Result<Id, &'static str> {
    match descriptor.map(|descriptor| descriptor.property) {
        Some(Property::Data {
            value: Value::Object(id),
            ..
        }) => Ok(id),
        _ => Err("specgraph assertion"),
    }
}

fn follows_chain(start: Id, expected: &[&str]) -> bool {
    let mut next = v3::object(start).prototype;
    for &name in expected {
        if next.map(Id::name) != Some(name) {
            return false;
        }
        next = next.and_then(|owner| v3::object(owner).prototype);
    }
    next.is_none()
}

// check: INTRINSIC-V3-ID-1
#[test]
fn exact_union_round_trips_and_bridges() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v2::objects().iter().map(|id| id.name()).collect();
    expected.extend(ADDED.iter().copied());
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let ids = v3::objects();
    verdict(v3::PROFILE == "locked-realm-bootstrap-v3")?;
    verdict(ids.iter().map(|id| id.name()).eq(expected.iter().copied()))?;
    verdict(
        ids.windows(2)
            .all(|pair| pair[0].name().as_bytes() < pair[1].name().as_bytes()),
    )?;
    verdict(ids.iter().copied().collect::<HashSet<_>>().len() == ids.len())?;
    for &current in ids {
        let name = current.name();
        verdict(v3::intrinsic(name) == Some(current))?;
        if let Some(old) = v2::intrinsic(name) {
            let bridged = Id::from_v2(old);
            verdict(bridged == current && current.as_v2() == Some(old))?;
            verdict(hash(bridged) == hash(current))?;
        } else {
            verdict(ADDED.contains(&name) && current.as_v2().is_none())?;
        }
    }
    for &old in v2::objects() {
        verdict(v2::intrinsic(old.name()) == Some(old))?;
        verdict(v3::intrinsic(old.name()) == Some(Id::from_v2(old)))?;
    }
    for &name in ADDED {
        verdict(v2::intrinsic(name).is_none() && earlier::intrinsic(name).is_none())?;
    }
    let alias = "Map.prototype[@@iterator]";
    verdict(
        v3::intrinsic(alias).is_none()
            && v2::intrinsic(alias).is_none()
            && earlier::intrinsic(alias).is_none(),
    )
}

// check: INTRINSIC-V3-ID-1
#[test]
fn exact_canonical_name_admission() -> Result<(), &'static str> {
    let expected: HashSet<_> = v2::objects()
        .iter()
        .map(|old| old.name())
        .chain(ADDED.iter().copied())
        .collect();
    for name in &expected {
        for query in [
            name.to_ascii_lowercase(),
            name.to_ascii_uppercase(),
            format!("{name}\0"),
            format!(" {name}"),
            format!("{name}\u{200d}"),
            name.replace('.', "\u{ff0e}"),
        ] {
            verdict(v3::intrinsic(&query).map(Id::name) == expected.get(query.as_str()).copied())?;
        }
    }
    verdict(v3::intrinsic("").is_none())
}

// check: INTRINSIC-V3-SHAPE-1
#[test]
fn ordered_map_and_map_iterator_rows() -> Result<(), &'static str> {
    let map = id("Map.prototype")?;
    let iterator = id("MapIteratorPrototype")?;
    let iterator_key = Key::Symbol(symbol("iterator")?);
    let tag_key = Key::Symbol(symbol("toStringTag")?);
    let expected_map = [
        model_data(Key::String("constructor"), Value::Object(id("Map")?)),
        model_method("Map.prototype", "clear")?,
        model_method("Map.prototype", "delete")?,
        model_method("Map.prototype", "entries")?,
        model_method("Map.prototype", "forEach")?,
        model_method("Map.prototype", "get")?,
        model_method("Map.prototype", "has")?,
        model_method("Map.prototype", "keys")?,
        model_method("Map.prototype", "set")?,
        OwnProperty {
            key: Key::String("size"),
            enumerable: false,
            configurable: false,
            property: Property::Accessor {
                get: Some(id("Map.prototype.get size")?),
                set: None,
            },
        },
        model_method("Map.prototype", "values")?,
        model_data(iterator_key, Value::Object(id("Map.prototype.entries")?)),
        model_data(tag_key, Value::String("Map")),
    ];
    let expected_iterator = [
        model_method("MapIteratorPrototype", "next")?,
        model_data(tag_key, Value::String("Map Iterator")),
    ];
    for (owner, expected) in [(map, &expected_map[..]), (iterator, &expected_iterator[..])] {
        let object = v3::object(owner);
        verdict(object.own == expected)?;
        verdict(object.call == Dispatch::Absent && object.construct == Dispatch::Absent)?;
    }
    verdict(follows_chain(map, &["Object.prototype"]))?;
    verdict(follows_chain(
        iterator,
        &["Iterator.prototype", "Object.prototype"],
    ))
}

// check: INTRINSIC-V3-SHAPE-1
#[test]
fn added_function_names_arities_and_dispatch() -> Result<(), &'static str> {
    for &name in ADDED.iter().filter(|name| name.contains('.')) {
        let (_, property) = name
            .rsplit_once('.')
            .ok_or("invalid added function vector")?;
        let function = id(name)?;
        let expected_length: f64 = if property == "forEach" { 1.0 } else { 0.0 };
        let object = v3::object(function);
        verdict(follows_chain(
            function,
            &["Function.prototype", "Object.prototype"],
        ))?;
        verdict(object.call == Dispatch::Native && object.construct == Dispatch::Absent)?;
        verdict(
            object.own
                == [
                    model_data(
                        Key::String("length"),
                        Value::NumberBits(expected_length.to_bits()),
                    ),
                    model_data(Key::String("name"), Value::String(property)),
                ],
        )?;
    }
    Ok(())
}

// check: INTRINSIC-V3-ID-1, INTRINSIC-V3-SHAPE-1
#[test]
fn iterator_alias_and_inherited_members_preserve_identity() -> Result<(), &'static str> {
    let map = id("Map.prototype")?;
    let iterator = id("MapIteratorPrototype")?;
    let array_iterator = id("ArrayIteratorPrototype")?;
    let base = id("Iterator.prototype")?;
    let iterator_symbol = symbol("iterator")?;
    let alias = descriptor_object(v3::own_symbol(map, iterator_symbol))?;
    let entries = descriptor_object(v3::own_string(map, &utf16("entries")))?;
    verdict(
        alias == entries && alias == id("Map.prototype.entries")? && hash(alias) == hash(entries),
    )?;
    let base_descriptor = v3::own_symbol(base, iterator_symbol).ok_or("specgraph assertion")?;
    let base_method = descriptor_object(Some(base_descriptor))?;
    let old_base = v2::intrinsic("Iterator.prototype").ok_or("v2 vector identity missing")?;
    let old_method = v2::own_symbol(old_base, iterator_symbol).ok_or("v2 vector method missing")?;
    verdict(*base_descriptor == bridge_own(old_method) && base_method != alias)?;
    let constructor = v3::own_string(base, &utf16("constructor")).ok_or("specgraph assertion")?;
    verdict(matches!(
        constructor.property,
        Property::Accessor {
            get: Some(_),
            set: Some(_)
        }
    ))?;
    for prototype in [array_iterator, iterator] {
        verdict(follows_chain(
            prototype,
            &["Iterator.prototype", "Object.prototype"],
        ))?;
        verdict(v3::own_symbol(prototype, iterator_symbol).is_none())?;
        verdict(v3::own_string(prototype, &utf16("constructor")).is_none())?;
    }
    let array_next = descriptor_object(v3::own_string(array_iterator, &utf16("next")))?;
    let map_next = descriptor_object(v3::own_string(iterator, &utf16("next")))?;
    verdict(
        map_next == id("MapIteratorPrototype.next")?
            && array_next == id("ArrayIteratorPrototype.next")?,
    )?;
    verdict(
        array_next != map_next
            && v3::object(array_next).call == Dispatch::Native
            && v3::object(map_next).call == Dispatch::Native,
    )
}

// check: INTRINSIC-V3-SHAPE-1
#[test]
fn unchanged_v2_rows_translate_field_for_field() -> Result<(), &'static str> {
    let iterator_symbol = symbol("iterator")?;
    for &old_id in v2::objects() {
        let old = v2::object(old_id);
        let object = v3::object(id(old_id.name())?);
        verdict(
            object.prototype == old.prototype.map(Id::from_v2)
                && object.call == old.call
                && object.construct == old.construct
                && object.extensible == old.extensible,
        )?;
        if old_id.name() == "Map.prototype" {
            let keys_to_add = ["clear", "entries", "forEach", "keys", "values"];
            let retained = object.own.iter().filter(|own| match own.key {
                Key::String(name) => !keys_to_add.contains(&name),
                Key::Symbol(key) => key != iterator_symbol,
            });
            verdict(retained.copied().eq(old.own.iter().map(bridge_own)))?;
        } else {
            verdict(
                object
                    .own
                    .iter()
                    .copied()
                    .eq(old.own.iter().map(bridge_own)),
            )?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V3-CLOSED-1
#[test]
fn canonical_graph_is_closed_and_frozen() -> Result<(), &'static str> {
    let admitted: HashSet<_> = v3::objects().iter().copied().collect();
    let is_admitted = |id: Id| admitted.contains(&id) && v3::intrinsic(id.name()) == Some(id);
    for &owner in &admitted {
        verdict(is_admitted(owner))?;
        let object = v3::object(owner);
        verdict(!object.extensible)?;
        for descriptor in object.own {
            verdict(!descriptor.enumerable && !descriptor.configurable)?;
            match descriptor.property {
                Property::Data { value, writable } => {
                    verdict(!writable)?;
                    if let Value::Object(target) = value {
                        verdict(is_admitted(target))?;
                    }
                }
                Property::Accessor { get, set } => {
                    verdict(get.into_iter().chain(set).all(is_admitted))?;
                }
            }
        }
        let mut seen = HashSet::from([owner]);
        let mut prototype = object.prototype;
        while let Some(target) = prototype {
            verdict(is_admitted(target) && seen.insert(target))?;
            prototype = v3::object(target).prototype;
        }
    }
    let map = id("Map")?;
    let map_prototype = id("Map.prototype")?;
    verdict(descriptor_object(v3::own_string(map, &utf16("prototype")))? == map_prototype)?;
    verdict(descriptor_object(v3::own_string(map_prototype, &utf16("constructor")))? == map)
}

fn mutations(name: &str) -> impl Iterator<Item = Vec<u16>> + '_ {
    let original = utf16(name);
    let mut seed = 0x3c6e_f372_u32;
    let random = (0..16).map(move |_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mut changed = utf16(name);
        let offset = (seed >> 16) as usize % (changed.len() + 1);
        changed.insert(offset, seed as u16);
        changed
    });
    [
        original.clone(),
        utf16(&name.to_ascii_uppercase()),
        utf16(&name.to_ascii_lowercase()),
        original.iter().copied().chain([0]).collect(),
        original.iter().copied().chain([0xD800]).collect(),
        original.iter().copied().chain([0xDC00]).collect(),
    ]
    .into_iter()
    .chain(random)
}

// check: INTRINSIC-V3-SHAPE-1
#[test]
fn own_lookups_match_exact_utf16_and_symbol_identity() -> Result<(), &'static str> {
    for &owner in v3::objects() {
        let descriptors = v3::object(owner).own;
        let mut found_symbol = false;
        for descriptor in descriptors {
            match descriptor.key {
                Key::String(name) => {
                    verdict(!found_symbol)?;
                    for query in mutations(name) {
                        let expected = descriptors.iter().find(|own| {
                            matches!(own.key, Key::String(candidate) if exact_utf16(candidate, &query))
                        });
                        verdict(v3::own_string(owner, &query) == expected)?;
                    }
                }
                Key::Symbol(_) => found_symbol = true,
            }
        }
        for &symbol in v2::symbols() {
            let expected = descriptors
                .iter()
                .find(|own| own.key == Key::Symbol(symbol));
            verdict(v3::own_symbol(owner, symbol) == expected)?;
        }
        for query in [&[][..], &[0xD800], &[0xDC00]] {
            let expected = descriptors.iter().find(
                |own| matches!(own.key, Key::String(candidate) if exact_utf16(candidate, query)),
            );
            verdict(v3::own_string(owner, query) == expected)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V3-GLOBALS-1
#[test]
fn global_recipes_and_well_known_symbols_follow_v2() -> Result<(), &'static str> {
    let old_globals = v2::initial_globals();
    let globals = v3::initial_globals();
    verdict(globals.len() == old_globals.len())?;
    for (global, old) in globals.iter().zip(old_globals) {
        let expected = match old.value {
            earlier::GlobalValue::Static(value) => GlobalValue::Static(bridge_value(value)),
            earlier::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            earlier::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        verdict(
            global.name == old.name
                && global.writable == old.writable
                && global.enumerable == old.enumerable
                && global.configurable == old.configurable
                && global.value == expected,
        )?;
    }
    for (name, prototype) in [("Map", "Map.prototype"), ("Iterator", "Iterator.prototype")] {
        let canonical = id(name)?;
        let value = globals
            .iter()
            .find(|global| global.name == name)
            .map(|global| global.value);
        verdict(value == Some(GlobalValue::Static(Value::Object(canonical))))?;
        verdict(
            descriptor_object(v3::own_string(canonical, &utf16("prototype")))? == id(prototype)?,
        )?;
    }
    let map_constructor =
        descriptor_object(v3::own_string(id("Map.prototype")?, &utf16("constructor")))?;
    verdict(map_constructor == id("Map")?)?;
    verdict(v3::symbols() == v2::symbols())?;
    for &symbol in v2::symbols() {
        verdict(v3::symbol(symbol.name()) == Some(symbol))?;
        for query in [
            symbol.name().to_ascii_uppercase(),
            format!("{}\0", symbol.name()),
        ] {
            verdict(v3::symbol(&query) == v2::symbol(&query))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V3-GLOBALS-1
#[test]
fn protected_names_match_exact_utf16() -> Result<(), &'static str> {
    let names: HashSet<_> = v2::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain(["eval", "Function"])
        .collect();
    for name in &names {
        for query in mutations(name) {
            let expected = names.iter().any(|name| exact_utf16(name, &query));
            verdict(v3::is_protected(&query) == expected && v2::is_protected(&query) == expected)?;
        }
    }
    verdict(!v3::is_protected(&[]) && !v3::is_protected(&[0xD800]))
}
