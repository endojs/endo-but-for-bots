#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v19 as previous;
use pigiron_intrinsic_manifest_v20 as current;
use std::collections::HashSet;

const NEW_NAME: &str = "String.prototype.charCodeAt";
const OWNER: &str = "String.prototype";

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn same_edge(before: Option<previous::Id>, after: Option<current::Id>) -> bool {
    before.map(previous::Id::name) == after.map(current::Id::name)
        && after.is_none_or(|id| current::intrinsic(id.name()) == Some(id))
}

fn same_value(before: previous::Value, after: current::Value) -> bool {
    match (before, after) {
        (previous::Value::Undefined, current::Value::Undefined) => true,
        (previous::Value::NumberBits(a), current::Value::NumberBits(b)) => a == b,
        (previous::Value::String(a), current::Value::String(b)) => a == b,
        (previous::Value::Object(a), current::Value::Object(b)) => same_edge(Some(a), Some(b)),
        (previous::Value::Symbol(a), current::Value::Symbol(b)) => a == b,
        _ => false,
    }
}

fn same_row(before: &previous::OwnProperty, after: &current::OwnProperty) -> bool {
    before.key == after.key
        && before.enumerable == after.enumerable
        && before.configurable == after.configurable
        && match (before.property, after.property) {
            (
                previous::Property::Data {
                    value: a,
                    writable: w,
                },
                current::Property::Data {
                    value: b,
                    writable: x,
                },
            ) => w == x && same_value(a, b),
            (
                previous::Property::Accessor { get: a, set: b },
                current::Property::Accessor { get: g, set: s },
            ) => same_edge(a, g) && same_edge(b, s),
            _ => false,
        }
}

fn frozen_data(key: &'static str, value: current::Value) -> current::OwnProperty {
    current::OwnProperty {
        key: current::Key::String(key),
        enumerable: false,
        configurable: false,
        property: current::Property::Data {
            value,
            writable: false,
        },
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// check: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
#[test]
fn exact_catalogue_and_revision_bridge() -> Result<(), &'static str> {
    let before = previous::objects();
    let after = current::objects();
    let mut expected: Vec<_> = before.iter().map(|id| id.name()).collect();
    expected.push(NEW_NAME);
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let names: Vec<_> = after.iter().map(|id| id.name()).collect();
    let expected_span = [
        "String",
        "String.fromCharCode",
        "String.prototype",
        "String.prototype.charCodeAt",
        "String.prototype.slice",
        "String.prototype.toString",
        "String.prototype.valueOf",
        "String.prototype[@@iterator]",
    ];
    verdict(
        current::PROFILE == "locked-realm-bootstrap-v20"
            && before.len() == 211
            && after.len() == 212
            && names == expected
            && names.get(172..180) == Some(expected_span.as_slice())
            && names
                .windows(2)
                .all(|pair| pair[0].as_bytes() < pair[1].as_bytes())
            && after.iter().copied().collect::<HashSet<_>>().len() == 212
            && before.iter().copied().all(|id| {
                let lifted = current::Id::from_v19(id);
                lifted.name() == id.name()
                    && lifted.as_v19() == Some(id)
                    && current::intrinsic(id.name()) == Some(lifted)
            })
            && after.iter().all(|id| {
                current::intrinsic(id.name()) == Some(*id)
                    && id.as_v19() == previous::intrinsic(id.name())
            })
            && previous::intrinsic(NEW_NAME).is_none(),
    )
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn exact_canonical_name_queries() -> Result<(), &'static str> {
    let mut queries = vec![
        String::new(),
        "charCodeAt".to_owned(),
        "String.prototype.CharCodeAt".to_owned(),
        "String.prototype.charcodeat".to_owned(),
        "String.prototype.charCodeA".to_owned(),
        "String.prototype.charCodeAt.extra".to_owned(),
        "\u{feff}String.prototype.charCodeAt".to_owned(),
        "String.prototype.charCodeAt\0".to_owned(),
    ];
    // A fixed seed chooses mutation positions across the independently enumerated names.
    let mut seed = 0x4832_8334_90dd_c6e9_u64;
    for name in previous::objects()
        .iter()
        .map(|id| id.name())
        .chain([NEW_NAME])
    {
        let positions: Vec<_> = name.char_indices().map(|(index, _)| index).collect();
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let position = positions[(seed % positions.len() as u64) as usize];
        let mut nul_inserted = name.to_owned();
        nul_inserted.insert(position, '\0');
        queries.push(nul_inserted);
        queries.push(name[..position].to_owned());
        queries.push(name[position..].to_owned());
    }
    let Some(new_id) = current::intrinsic(NEW_NAME) else {
        return verdict(false);
    };
    verdict(queries.iter().all(|query| {
        let expected = if query == NEW_NAME {
            Some(new_id)
        } else {
            previous::intrinsic(query).map(current::Id::from_v19)
        };
        current::intrinsic(query) == expected
    }))
}

// check: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-SHAPE-1
#[test]
fn preserves_every_retained_object_and_edge() -> Result<(), &'static str> {
    for old_id in previous::objects().iter().copied() {
        let Some(id) = current::intrinsic(old_id.name()) else {
            return verdict(false);
        };
        let before = previous::object(old_id);
        let after = current::object(id);
        if !same_edge(before.prototype, after.prototype)
            || before.call != after.call
            || before.construct != after.construct
            || before.extensible != after.extensible
            || previous::scalar_slot(old_id) != current::scalar_slot(id)
        {
            return verdict(false);
        }

        let inherited: Vec<_> = after
            .own
            .iter()
            .filter(|row| old_id.name() != OWNER || row.key != current::Key::String("charCodeAt"))
            .collect();
        if before.own.len() != inherited.len()
            || !before
                .own
                .iter()
                .zip(inherited)
                .all(|(a, b)| same_row(a, b))
        {
            return verdict(false);
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-SHAPE-1
#[test]
fn new_function_and_owner_have_exact_frozen_rows() -> Result<(), &'static str> {
    let (Some(method), Some(owner), Some(function_prototype), Some(iterator)) = (
        current::intrinsic(NEW_NAME),
        current::intrinsic(OWNER),
        current::intrinsic("Function.prototype"),
        previous::symbol("iterator"),
    ) else {
        return verdict(false);
    };
    let expected_function = [
        frozen_data("length", current::Value::NumberBits(0x3ff0_0000_0000_0000)),
        frozen_data("name", current::Value::String("charCodeAt")),
    ];
    let expected_keys = [
        current::Key::String("length"),
        current::Key::String("constructor"),
        current::Key::String("charCodeAt"),
        current::Key::String("slice"),
        current::Key::String("toString"),
        current::Key::String("valueOf"),
        current::Key::Symbol(iterator),
    ];
    let expected_method = frozen_data("charCodeAt", current::Value::Object(method));
    let shape = current::object(method);
    let rows = current::object(owner).own;
    verdict(
        shape.prototype == Some(function_prototype)
            && shape.call == current::Dispatch::Native
            && shape.construct == current::Dispatch::Absent
            && !shape.extensible
            && current::scalar_slot(method).is_none()
            && shape.own == expected_function
            && rows.iter().map(|row| row.key).eq(expected_keys)
            && rows.get(2) == Some(&expected_method),
    )
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn own_queries_match_only_exact_ordered_rows() -> Result<(), &'static str> {
    let exact = units("charCodeAt");
    let variants = [
        units("CharCodeAt"),
        units("charcodeat"),
        units("\u{feff}charCodeAt"),
        units("charCodeAt\0"),
        [vec![0xd800], exact.clone()].concat(),
        [exact.clone(), vec![0xdfff]].concat(),
        units(NEW_NAME),
        Vec::new(),
    ];
    for id in current::objects().iter().copied() {
        let rows = current::object(id).own;
        let method_hit = current::own_string(id, &exact);
        if (id.name() == OWNER) != method_hit.is_some()
            || variants
                .iter()
                .any(|variant| current::own_string(id, variant).is_some())
        {
            return verdict(false);
        }
        for row in rows {
            if let current::Key::String(text) = row.key {
                if current::own_string(id, &units(text)) != Some(row) {
                    return verdict(false);
                }
            }
        }
        for &symbol in previous::symbols() {
            if current::own_symbol(id, symbol)
                != rows
                    .iter()
                    .find(|row| row.key == current::Key::Symbol(symbol))
            {
                return verdict(false);
            }
        }
    }
    let Some(method) = current::intrinsic(NEW_NAME) else {
        return verdict(false);
    };
    verdict(current::own_string(method, &units("call")).is_none())
}

// check: INTRINSIC-STRCCA-ID-1
#[test]
fn global_recipes_protection_and_symbols_are_retained() -> Result<(), &'static str> {
    let before = previous::initial_globals();
    let after = current::initial_globals();
    if before.len() != 30 || after.len() != 30 {
        return verdict(false);
    }
    for (old, new) in before.iter().zip(after) {
        let value_matches = match (old.value, new.value) {
            (previous::GlobalValue::Static(a), current::GlobalValue::Static(b)) => same_value(a, b),
            (previous::GlobalValue::CompartmentGlobal, current::GlobalValue::CompartmentGlobal)
            | (
                previous::GlobalValue::CompartmentConstructor,
                current::GlobalValue::CompartmentConstructor,
            ) => true,
            _ => false,
        };
        if !value_matches
            || old.name != new.name
            || old.writable != new.writable
            || old.enumerable != new.enumerable
            || old.configurable != new.configurable
        {
            return verdict(false);
        }
    }
    let queries = [
        units("String"),
        units("charCodeAt"),
        units("\u{feff}String"),
        units("String\0"),
        units("string"),
        vec![0xd800],
        vec![0xdfff],
        [units("String"), vec![0xd800]].concat(),
    ];
    verdict(
        current::is_protected(&units("String"))
            && !current::is_protected(&units("charCodeAt"))
            && before.iter().all(|row| {
                let input = units(row.name);
                current::is_protected(&input) == previous::is_protected(&input)
            })
            && queries
                .iter()
                .all(|input| current::is_protected(input) == previous::is_protected(input))
            && current::symbols().len() == 13
            && current::symbols() == previous::symbols()
            && previous::symbols()
                .iter()
                .all(|&id| current::symbol(id.name()) == Some(id)),
    )
}
