#![forbid(unsafe_code)]

use std::collections::HashSet;

use pigiron_intrinsic_manifest_v27 as v27;
use pigiron_intrinsic_manifest_v28 as v28;
use v28::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};

type Verdict = Result<(), &'static str>;

fn expect(satisfied: bool) -> Verdict {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<Id, &'static str> {
    v28::intrinsic(name).ok_or("specgraph assertion")
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn value_matches(old: v27::Value, new: Value) -> bool {
    match (old, new) {
        (v27::Value::Undefined, Value::Undefined) => true,
        (v27::Value::NumberBits(a), Value::NumberBits(b)) => a == b,
        (v27::Value::String(a), Value::String(b)) => a == b,
        (v27::Value::Symbol(a), Value::Symbol(b)) => a == b,
        (v27::Value::Object(a), Value::Object(b)) => b.as_v27() == Some(a) && b.name() == a.name(),
        _ => false,
    }
}

fn edge_matches(old: Option<v27::Id>, new: Option<Id>) -> bool {
    match (old, new) {
        (None, None) => true,
        (Some(a), Some(b)) => b.as_v27() == Some(a) && b.name() == a.name(),
        _ => false,
    }
}

fn own_matches(old: &v27::OwnProperty, new: &OwnProperty) -> bool {
    if old.key != new.key
        || old.enumerable != new.enumerable
        || old.configurable != new.configurable
    {
        return false;
    }
    match (old.property, new.property) {
        (
            v27::Property::Data {
                value: a,
                writable: aw,
            },
            Property::Data {
                value: b,
                writable: bw,
            },
        ) => aw == bw && value_matches(a, b),
        (
            v27::Property::Accessor { get: ag, set: aset },
            Property::Accessor { get: bg, set: bset },
        ) => edge_matches(ag, bg) && edge_matches(aset, bset),
        _ => false,
    }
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

// check: INTRINSIC-JSON-ID-1
#[test]
fn canonical_names_are_the_exact_sorted_successor_inventory() -> Result<(), &'static str> {
    let old = v27::objects();
    let all = v28::objects();
    expect(old.len() == 231 && all.len() == 234)?;
    expect(all.iter().copied().collect::<HashSet<_>>().len() == 234)?;
    let additions = ["JSON", "JSON.parse", "JSON.stringify"];
    let mut expected: Vec<_> = old.iter().map(|id| id.name()).chain(additions).collect();
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    expect(all.iter().map(|id| id.name()).eq(expected))?;
    let position = all
        .iter()
        .position(|id| id.name() == "JSON")
        .ok_or("specgraph assertion")?;
    expect(position > 0 && all[position - 1].name().starts_with("Iterator"))?;
    expect(all.get(position + 3).map(|id| id.name()) == Some("Map"))?;
    for name in additions {
        let found = id(name)?;
        expect(found.name() == name && found.as_v27().is_none() && v27::intrinsic(name).is_none())?;
    }
    for &found in all {
        expect(v28::intrinsic(found.name()) == Some(found))?;
    }
    Ok(())
}

// check: INTRINSIC-JSON-LIFT-1
#[test]
fn every_inherited_identity_and_ordered_edge_round_trips() -> Result<(), &'static str> {
    let mut lifted = HashSet::new();
    for &old_id in v27::objects() {
        let new_id = Id::from_v27(old_id);
        expect(lifted.insert(new_id) && new_id.as_v27() == Some(old_id))?;
        expect(new_id == id(old_id.name())? && new_id.name() == old_id.name())?;
        let old = v27::object(old_id);
        let new = v28::object(new_id);
        expect(edge_matches(old.prototype, new.prototype))?;
        expect(old.call == new.call && old.construct == new.construct)?;
        expect(
            old.extensible == new.extensible
                && v27::scalar_slot(old_id) == v28::scalar_slot(new_id),
        )?;
        expect(old.own.len() == new.own.len())?;
        for (a, b) in old.own.iter().zip(new.own) {
            expect(own_matches(a, b))?;
        }
    }
    let projected: Vec<_> = v28::objects()
        .iter()
        .filter_map(|&id| id.as_v27())
        .collect();
    expect(projected == v27::objects())
}

// check: INTRINSIC-JSON-SHAPE-1, INTRINSIC-JSON-QUERY-1
#[test]
fn namespace_has_only_its_frozen_ordered_methods_and_symbol_tag() -> Result<(), &'static str> {
    let namespace = id("JSON")?;
    let tag = v27::symbol("toStringTag").ok_or("predecessor Symbol.toStringTag missing")?;
    let expected = [
        frozen(Key::String("parse"), Value::Object(id("JSON.parse")?)),
        frozen(
            Key::String("stringify"),
            Value::Object(id("JSON.stringify")?),
        ),
        frozen(Key::Symbol(tag), Value::String("JSON")),
    ];
    let object = v28::object(namespace);
    expect(object.prototype == Some(id("Object.prototype")?))?;
    expect(object.call == Dispatch::Absent && object.construct == Dispatch::Absent)?;
    expect(!object.extensible && v28::scalar_slot(namespace).is_none())?;
    expect(object.own == expected)?;
    expect(v28::own_string(namespace, &units("parse")) == expected.first())?;
    expect(v28::own_string(namespace, &units("stringify")) == expected.get(1))?;
    expect(v28::own_symbol(namespace, tag) == expected.get(2))?;
    for &symbol in v27::symbols() {
        if symbol != tag {
            expect(v28::own_symbol(namespace, symbol).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-JSON-SHAPE-1, INTRINSIC-JSON-QUERY-1
#[test]
fn each_method_has_its_own_frozen_arity_and_name() -> Result<(), &'static str> {
    for (full_name, bare_name, bits) in [
        ("JSON.parse", "parse", 0x4000_0000_0000_0000),
        ("JSON.stringify", "stringify", 0x4008_0000_0000_0000),
    ] {
        let method = id(full_name)?;
        let shape = v28::object(method);
        let rows = [
            frozen(Key::String("length"), Value::NumberBits(bits)),
            frozen(Key::String("name"), Value::String(bare_name)),
        ];
        expect(shape.prototype == Some(id("Function.prototype")?))?;
        expect(shape.call == Dispatch::Native && shape.construct == Dispatch::Absent)?;
        expect(!shape.extensible && v28::scalar_slot(method).is_none())?;
        expect(shape.own == rows)?;
        expect(v28::own_string(method, &units("length")) == rows.first())?;
        expect(v28::own_string(method, &units("name")) == rows.get(1))?;
        for &symbol in v27::symbols() {
            expect(v28::own_symbol(method, symbol).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-JSON-GLOBALS-1
#[test]
fn globals_insert_one_static_recipe_at_the_required_position() -> Result<(), &'static str> {
    let old = v27::initial_globals();
    let new = v28::initial_globals();
    expect(old.len() == 31 && new.len() == 32)?;
    let position = new
        .iter()
        .position(|entry| entry.name == "JSON")
        .ok_or("specgraph assertion")?;
    expect(position > 0 && new[position - 1].name == "Iterator")?;
    expect(new.get(position + 1).map(|entry| entry.name) == Some("Map"))?;
    expect(
        new[position]
            == (v28::Global {
                name: "JSON",
                value: GlobalValue::Static(Value::Object(id("JSON")?)),
                writable: false,
                enumerable: false,
                configurable: false,
            }),
    )?;
    for (a, b) in old
        .iter()
        .zip(new[..position].iter().chain(&new[position + 1..]))
    {
        expect(a.name == b.name && a.writable == b.writable)?;
        expect(a.enumerable == b.enumerable && a.configurable == b.configurable)?;
        let same_value = match (a.value, b.value) {
            (v27::GlobalValue::Static(a), GlobalValue::Static(b)) => value_matches(a, b),
            (v27::GlobalValue::CompartmentGlobal, GlobalValue::CompartmentGlobal)
            | (v27::GlobalValue::CompartmentConstructor, GlobalValue::CompartmentConstructor) => {
                true
            }
            _ => false,
        };
        expect(same_value)?;
    }
    Ok(())
}

// check: INTRINSIC-JSON-GLOBALS-1, INTRINSIC-JSON-QUERY-1
#[test]
fn symbols_and_protection_preserve_exact_spellings() -> Result<(), &'static str> {
    expect(v28::symbols().len() == 13 && v28::symbols() == v27::symbols())?;
    for &symbol in v27::symbols() {
        expect(v28::symbol(symbol.name()) == Some(symbol))?;
    }
    for spelling in [
        "Symbol.toStringTag",
        "tostringtag",
        "\u{feff}toStringTag",
        "toStringTag\0",
        "toStringTag/",
    ] {
        expect(v28::symbol(spelling) == v27::symbol(spelling) && v28::symbol(spelling).is_none())?;
    }
    let json = units("JSON");
    expect(v28::is_protected(&json) && !v27::is_protected(&json))?;
    for entry in v27::initial_globals() {
        expect(v27::is_protected(&units(entry.name)) && v28::is_protected(&units(entry.name)))?;
    }
    for spelling in ["eval", "Function"] {
        expect(v27::is_protected(&units(spelling)) && v28::is_protected(&units(spelling)))?;
    }
    for spelling in [
        "",
        "json",
        "Json",
        "JSO",
        "JSON.parse",
        "JSON.stringify",
        "JSON\0",
        "\u{feff}JSON",
        " JSON",
        "./JSON",
        "JSON/",
    ] {
        let name = units(spelling);
        expect(!v27::is_protected(&name) && !v28::is_protected(&name))?;
    }
    let mut malformed = units("JSON");
    malformed.insert(2, 0xdfff);
    expect(!v28::is_protected(&malformed))
}

// check: INTRINSIC-JSON-QUERY-1
#[test]
fn lookup_is_exact_and_own_only() -> Result<(), &'static str> {
    let namespace = id("JSON")?;
    for name in [
        "json",
        "JSON.",
        "JSON.Parse",
        "parse",
        "stringify",
        "JSON.parse\0",
        "\u{feff}JSON",
        "./JSON",
        "JSON/parse",
        "JSON.prototype",
        "JSON.rawJSON",
        "JSON.isRawJSON",
        "JSON.stringify.js",
    ] {
        expect(v28::intrinsic(name).is_none())?;
    }
    for key in [
        "constructor",
        "toString",
        "prototype",
        "length",
        "name",
        "Parse",
        "parse\0",
        "\u{feff}parse",
        "stringif",
        "./stringify",
        "toStringTag",
        "@@toStringTag",
        "Symbol.toStringTag",
        "rawJSON",
        "isRawJSON",
    ] {
        expect(v28::own_string(namespace, &units(key)).is_none())?;
    }
    let mut malformed = units("parse");
    malformed.insert(0, 0xd800);
    expect(v28::own_string(namespace, &malformed).is_none())?;
    for owner in [
        "Object",
        "Object.prototype",
        "Function.prototype",
        "Reflect",
        "JSON.parse",
        "JSON.stringify",
    ] {
        let owner = id(owner)?;
        for key in ["parse", "stringify"] {
            expect(v28::own_string(owner, &units(key)).is_none())?;
        }
    }
    expect(v28::own_string(id("JSON.parse")?, &units("call")).is_none())
}

fn static_object(value: GlobalValue) -> Result<Id, &'static str> {
    match value {
        GlobalValue::Static(Value::Object(id)) => Ok(id),
        _ => Err("specgraph assertion"),
    }
}

// check: INTRINSIC-JSON-ROUTE-1
#[test]
fn bootstrap_routes_match_canonical_lookup() -> Result<(), &'static str> {
    // This checks manifest metadata. Actual compartment and borrowed calls use the guest contract.
    expect(v28::PROFILE == "locked-realm-bootstrap-v28")?;
    let global = v28::initial_globals()
        .iter()
        .find(|global| global.name == "JSON")
        .ok_or("specgraph assertion")?;
    let namespace = static_object(global.value)?;
    expect(namespace == id("JSON")?)?;
    let namespace_object = v28::object(namespace);
    expect(
        namespace_object.call == Dispatch::Absent && namespace_object.construct == Dispatch::Absent,
    )?;
    let mut routes = HashSet::new();
    for (key, name) in [("parse", "JSON.parse"), ("stringify", "JSON.stringify")] {
        let own = v28::own_string(namespace, &units(key)).ok_or("specgraph assertion")?;
        let Property::Data {
            value: Value::Object(resolved),
            ..
        } = own.property
        else {
            return Err("specgraph assertion");
        };
        expect(resolved == id(name)? && resolved.name() == name && routes.insert(resolved))?;
        let object = v28::object(resolved);
        expect(object.call == Dispatch::Native && object.construct == Dispatch::Absent)?;
    }
    Ok(())
}

// check: INTRINSIC-JSON-LIFT-1, INTRINSIC-JSON-QUERY-1
#[test]
fn inherited_queries_follow_predecessor_own_rows() -> Result<(), &'static str> {
    for &old_id in v27::objects() {
        let new_id = id(old_id.name())?;
        for row in v27::object(old_id).own {
            let new = match row.key {
                Key::String(name) => v28::own_string(new_id, &units(name)),
                Key::Symbol(symbol) => v28::own_symbol(new_id, symbol),
            };
            expect(new.is_some_and(|new| own_matches(row, new)))?;
        }
        for &symbol in v27::symbols() {
            let old = v27::own_symbol(old_id, symbol);
            let new = v28::own_symbol(new_id, symbol);
            match (old, new) {
                (None, None) => {}
                (Some(a), Some(b)) => expect(own_matches(a, b))?,
                _ => return Err("specgraph assertion"),
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-JSON-GLOBALS-1, INTRINSIC-JSON-QUERY-1
#[test]
fn single_code_unit_protection_matches_predecessor() -> Result<(), &'static str> {
    for unit in 0..=u16::MAX {
        let name = [unit];
        expect(v28::is_protected(&name) == v27::is_protected(&name))?;
    }
    Ok(())
}
