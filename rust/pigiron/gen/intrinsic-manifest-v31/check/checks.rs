#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v30 as prev;
use pigiron_intrinsic_manifest_v31 as next;

const ASSERTION: &str = "specgraph assertion";
const ARRAY_PROTO: &str = "Array.prototype";
const METHODS: [(&str, &str); 3] = [
    ("includes", "Array.prototype.includes"),
    ("indexOf", "Array.prototype.indexOf"),
    ("lastIndexOf", "Array.prototype.lastIndexOf"),
];

fn verdict(passes: bool) -> Result<(), &'static str> {
    if passes { Ok(()) } else { Err(ASSERTION) }
}

fn id(name: &str) -> Result<next::Id, &'static str> {
    next::intrinsic(name).ok_or(ASSERTION)
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn same_value(old: prev::Value, new: next::Value) -> bool {
    match (old, new) {
        (prev::Value::Undefined, next::Value::Undefined) => true,
        (prev::Value::NumberBits(old), next::Value::NumberBits(new)) => old == new,
        (prev::Value::String(old), next::Value::String(new)) => old == new,
        (prev::Value::Symbol(old), next::Value::Symbol(new)) => old == new,
        (prev::Value::Object(old), next::Value::Object(new)) => old.name() == new.name(),
        _ => false,
    }
}

fn same_row(old: &prev::OwnProperty, new: &next::OwnProperty) -> bool {
    if old.key != new.key
        || old.enumerable != new.enumerable
        || old.configurable != new.configurable
    {
        return false;
    }
    match (old.property, new.property) {
        (
            prev::Property::Data {
                value: old,
                writable: old_writable,
            },
            next::Property::Data {
                value: new,
                writable: new_writable,
            },
        ) => old_writable == new_writable && same_value(old, new),
        (
            prev::Property::Accessor {
                get: old_get,
                set: old_set,
            },
            next::Property::Accessor {
                get: new_get,
                set: new_set,
            },
        ) => {
            old_get.map(prev::Id::name) == new_get.map(next::Id::name)
                && old_set.map(prev::Id::name) == new_set.map(next::Id::name)
        }
        _ => false,
    }
}

fn frozen_row(key: next::Key, value: next::Value) -> next::OwnProperty {
    next::OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: next::Property::Data {
            value,
            writable: false,
        },
    }
}

fn iterator() -> Result<next::SymbolId, &'static str> {
    prev::symbol("iterator").ok_or("missing predecessor iterator symbol")
}

// check: INTRINSIC-ARRSEARCH-ID-1, INTRINSIC-ARRSEARCH-LIFT-1
#[test]
fn inventory_and_inverse() -> Result<(), &'static str> {
    let mut expected: Vec<_> = prev::objects().iter().map(|id| id.name()).collect();
    expected.extend(METHODS.map(|(_, name)| name));
    expected.sort_unstable();
    let actual: Vec<_> = next::objects().iter().map(|id| id.name()).collect();
    verdict(
        next::PROFILE == "locked-realm-bootstrap-v31"
            && prev::objects().len() == 251
            && actual.len() == 254
            && actual == expected
            && actual.windows(2).all(|pair| pair[0] < pair[1]),
    )?;

    for &entry in next::objects() {
        verdict(
            next::intrinsic(entry.name()) == Some(entry)
                && entry.as_v30() == prev::intrinsic(entry.name()),
        )?;
    }
    for &entry in prev::objects() {
        let lifted = next::Id::from_v30(entry);
        verdict(
            lifted.name() == entry.name()
                && lifted.as_v30() == Some(entry)
                && next::intrinsic(entry.name()) == Some(lifted),
        )?;
    }

    let mut fresh_ids = std::collections::HashSet::new();
    for (_, name) in METHODS {
        let method = id(name)?;
        verdict(
            prev::intrinsic(name).is_none()
                && method.as_v30().is_none()
                && fresh_ids.insert(method),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-ARRSEARCH-ID-1
#[test]
fn canonical_misses() -> Result<(), &'static str> {
    for name in [
        "Array.prototype.IndexOf",
        "Array.prototype.indexOf\0",
        "Array.prototype.lastIndex",
        "Array.prototype.includes\u{feff}",
        "indexOf",
        "TypedArray.prototype.indexOf",
    ] {
        verdict(next::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-ARRSEARCH-GRAPH-1
#[test]
fn retained_graph() -> Result<(), &'static str> {
    for &old_id in prev::objects() {
        let new_id = id(old_id.name())?;
        let old = prev::object(old_id);
        let new = next::object(new_id);
        verdict(
            old.call == new.call
                && old.construct == new.construct
                && old.extensible == new.extensible
                && old.prototype.map(prev::Id::name) == new.prototype.map(next::Id::name)
                && prev::scalar_slot(old_id) == next::scalar_slot(new_id),
        )?;
        let kept: Vec<_> = new
            .own
            .iter()
            .filter(|row| {
                old_id.name() != ARRAY_PROTO
                    || METHODS
                        .iter()
                        .all(|&(key, _)| row.key != next::Key::String(key))
            })
            .collect();
        verdict(
            old.own.len() == kept.len()
                && old
                    .own
                    .iter()
                    .zip(kept)
                    .all(|(old, new)| same_row(old, new)),
        )?;
    }

    let array = next::object(id(ARRAY_PROTO)?);
    let typed_array = next::object(id("TypedArray.prototype")?);
    let values = id("Array.prototype.values")?;
    let to_string = id("Array.prototype.toString")?;
    let iterator = iterator()?;
    let has_edge =
        |obj: &next::Object, key, target| {
            obj.own.iter().any(|row| row.key == key && matches!(
            row.property,
            next::Property::Data { value: next::Value::Object(edge), .. } if edge == target
        ))
        };
    verdict(
        has_edge(array, next::Key::Symbol(iterator), values)
            && has_edge(array, next::Key::String("values"), values)
            && has_edge(array, next::Key::String("toString"), to_string)
            && has_edge(typed_array, next::Key::String("toString"), to_string)
            && id("Object.entries")? != id("Array.prototype.entries")?
            && id("Object.values")? != values,
    )
}

// check: INTRINSIC-ARRSEARCH-ARRAY-1
#[test]
fn array_prototype_inventory() -> Result<(), &'static str> {
    let rows = next::object(id(ARRAY_PROTO)?).own;
    let keys = [
        "length",
        "constructor",
        "entries",
        "every",
        "filter",
        "forEach",
        "includes",
        "indexOf",
        "join",
        "keys",
        "lastIndexOf",
        "map",
        "pop",
        "push",
        "reduce",
        "reduceRight",
        "some",
        "toString",
        "values",
    ];
    let expected: Vec<_> = keys
        .into_iter()
        .map(next::Key::String)
        .chain([next::Key::Symbol(iterator()?)])
        .collect();
    verdict(rows.iter().map(|row| row.key).eq(expected))?;
    for (key, name) in METHODS {
        let row = frozen_row(next::Key::String(key), next::Value::Object(id(name)?));
        verdict(rows.contains(&row))?;
    }
    Ok(())
}

// check: INTRINSIC-ARRSEARCH-METHOD-1
#[test]
fn function_records() -> Result<(), &'static str> {
    let parent = id("Function.prototype")?;
    for (key, name) in METHODS {
        let method = id(name)?;
        let expected = [
            frozen_row(
                next::Key::String("length"),
                next::Value::NumberBits(0x3ff0_0000_0000_0000),
            ),
            frozen_row(next::Key::String("name"), next::Value::String(key)),
        ];
        let record = next::object(method);
        verdict(
            record.prototype == Some(parent)
                && record.call == next::Dispatch::Native
                && record.construct == next::Dispatch::Absent
                && !record.extensible
                && next::scalar_slot(method).is_none()
                && record.own == expected,
        )?;
    }
    Ok(())
}

// check: INTRINSIC-ARRSEARCH-QUERY-1
#[test]
fn own_query_identity_and_misses() -> Result<(), &'static str> {
    let array = id(ARRAY_PROTO)?;
    let rows = next::object(array).own;
    for (key, _) in METHODS {
        let expected = rows.iter().find(|row| row.key == next::Key::String(key));
        verdict(expected.is_some() && next::own_string(array, &utf16(key)) == expected)?;
    }
    let iterator = iterator()?;
    let expected = rows
        .iter()
        .find(|row| row.key == next::Key::Symbol(iterator));
    verdict(expected.is_some() && next::own_symbol(array, iterator) == expected)?;

    for spelling in [
        "Symbol.iterator",
        "IndexOf",
        "index",
        "indexOf\0",
        " includes",
        "\u{feff}lastIndexOf",
        "Array.prototype.includes",
    ] {
        verdict(next::own_string(array, &utf16(spelling)).is_none())?;
    }
    let mut surrogate_suffix = utf16("includes");
    surrogate_suffix.push(0xd800);
    verdict(next::own_string(array, &surrogate_suffix).is_none())
}

// check: INTRINSIC-ARRSEARCH-QUERY-1
#[test]
fn owner_boundary_and_shared_symbols() -> Result<(), &'static str> {
    for owner in [
        "Array",
        "Object.prototype",
        "TypedArray.prototype",
        "Uint8Array.prototype",
    ] {
        let owner = id(owner)?;
        for (key, _) in METHODS {
            verdict(next::own_string(owner, &utf16(key)).is_none())?;
        }
    }
    verdict(next::symbols().len() == 13 && next::symbols() == prev::symbols())?;
    verdict(
        next::symbol("iterator") == Some(iterator()?) && next::symbol("Symbol.iterator").is_none(),
    )?;
    for &symbol in prev::symbols() {
        let name = symbol.name();
        verdict(next::symbol(name) == prev::symbol(name))?;
        for changed in [
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            format!("{name} "),
            format!("Symbol.{name}"),
        ] {
            verdict(next::symbol(&changed) == prev::symbol(&changed))?;
        }
    }
    for (_, name) in METHODS {
        let method = id(name)?;
        for key in ["prototype", "call"] {
            verdict(next::own_string(method, &utf16(key)).is_none())?;
        }
        for &symbol in prev::symbols() {
            verdict(next::own_symbol(method, symbol).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRSEARCH-QUERY-1
#[test]
fn own_queries_match_raw_descriptors() -> Result<(), &'static str> {
    for &entry in next::objects() {
        let rows = next::object(entry).own;
        for row in rows {
            if let next::Key::String(key) = row.key {
                verdict(next::own_string(entry, &utf16(key)) == Some(row))?;
                let mutated = format!("{key}\0");
                let expected = rows
                    .iter()
                    .find(|row| matches!(row.key, next::Key::String(key) if key == mutated));
                verdict(next::own_string(entry, &utf16(&mutated)) == expected)?;
            }
        }
        for &symbol in prev::symbols() {
            let expected = rows.iter().find(|row| row.key == next::Key::Symbol(symbol));
            verdict(next::own_symbol(entry, symbol) == expected)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRSEARCH-GLOBALS-1
#[test]
fn initial_recipes() -> Result<(), &'static str> {
    let old = prev::initial_globals();
    let new = next::initial_globals();
    verdict(old.len() == 33 && new.len() == 33)?;
    for (old, new) in old.iter().zip(new) {
        let same_recipe = match (old.value, new.value) {
            (prev::GlobalValue::Static(old), next::GlobalValue::Static(new)) => {
                same_value(old, new)
            }
            (prev::GlobalValue::CompartmentGlobal, next::GlobalValue::CompartmentGlobal)
            | (
                prev::GlobalValue::CompartmentConstructor,
                next::GlobalValue::CompartmentConstructor,
            ) => true,
            _ => false,
        };
        verdict(
            old.name == new.name
                && old.writable == new.writable
                && old.enumerable == new.enumerable
                && old.configurable == new.configurable
                && same_recipe,
        )?;
    }
    for name in ["Array", "Object"] {
        let constructor = id(name)?;
        verdict(new.iter().any(|global| {
            global.name == name
                && global.value == next::GlobalValue::Static(next::Value::Object(constructor))
        }))?;
    }
    Ok(())
}

// check: INTRINSIC-ARRSEARCH-PROTECT-1
#[test]
fn exact_utf16_protection() -> Result<(), &'static str> {
    for unit in 0..=u16::MAX {
        verdict(next::is_protected(&[unit]) == prev::is_protected(&[unit]))?;
    }
    for name in ["Array", "Object", "Proxy"] {
        let units = utf16(name);
        verdict(next::is_protected(&units) && prev::is_protected(&units))?;
    }
    for name in ["Array\0", "\u{feff}Array"]
        .into_iter()
        .chain(METHODS.into_iter().flat_map(|(key, name)| [key, name]))
    {
        let units = utf16(name);
        verdict(!next::is_protected(&units) && !prev::is_protected(&units))?;
    }
    for name in prev::objects()
        .iter()
        .map(|entry| entry.name())
        .chain(prev::initial_globals().iter().map(|entry| entry.name))
        .chain([""])
    {
        let units = utf16(name);
        verdict(next::is_protected(&units) == prev::is_protected(&units))?;
        for offset in 0..units.len() {
            verdict(next::is_protected(&units[..offset]) == prev::is_protected(&units[..offset]))?;
        }
    }
    let mut state: u32 = 0x7482_c50d;
    for index in 0..4096 {
        let mut units = Vec::with_capacity(index % 32);
        for _ in 0..(index % 32) {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            units.push((state >> 16) as u16);
        }
        verdict(next::is_protected(&units) == prev::is_protected(&units))?;
    }
    Ok(())
}
