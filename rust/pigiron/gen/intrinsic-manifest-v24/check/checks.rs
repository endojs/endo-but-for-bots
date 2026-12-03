#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v23 as v23;
use pigiron_intrinsic_manifest_v24 as v24;

const METHODS: [(&str, &str); 1] = [("fromCodePoint", "String.fromCodePoint")];
const OWNER: &str = "String";

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<v24::Id, &'static str> {
    v24::intrinsic(name).ok_or("specgraph assertion")
}

fn lift_id(id: Option<v23::Id>) -> Option<v24::Id> {
    id.map(v24::Id::from_v23)
}

fn lift_value(value: v23::Value) -> v24::Value {
    match value {
        v23::Value::Undefined => v24::Value::Undefined,
        v23::Value::NumberBits(bits) => v24::Value::NumberBits(bits),
        v23::Value::String(string) => v24::Value::String(string),
        v23::Value::Object(object) => v24::Value::Object(v24::Id::from_v23(object)),
        v23::Value::Symbol(symbol) => v24::Value::Symbol(symbol),
    }
}

fn lift_descriptor(old: &v23::OwnProperty) -> v24::OwnProperty {
    let property = match old.property {
        v23::Property::Data { value, writable } => v24::Property::Data {
            value: lift_value(value),
            writable,
        },
        v23::Property::Accessor { get, set } => v24::Property::Accessor {
            get: lift_id(get),
            set: lift_id(set),
        },
    };
    v24::OwnProperty {
        key: old.key,
        enumerable: old.enumerable,
        configurable: old.configurable,
        property,
    }
}

fn lift_global(old: &v23::Global) -> v24::Global {
    let value = match old.value {
        v23::GlobalValue::Static(value) => v24::GlobalValue::Static(lift_value(value)),
        v23::GlobalValue::CompartmentGlobal => v24::GlobalValue::CompartmentGlobal,
        v23::GlobalValue::CompartmentConstructor => v24::GlobalValue::CompartmentConstructor,
    };
    v24::Global {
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

fn data(key: &'static str, value: v24::Value) -> v24::OwnProperty {
    v24::OwnProperty {
        key: v24::Key::String(key),
        enumerable: false,
        configurable: false,
        property: v24::Property::Data {
            value,
            writable: false,
        },
    }
}

fn assert_copy_debug_eq<T: Clone + Copy + std::fmt::Debug + Eq + PartialEq>() {}
fn assert_hash<T: std::hash::Hash>() {}

// check: INTRINSIC-FROM-CODE-POINT-QUERY-1
#[test]
fn documented_traits_and_reexport_identities_compile() -> Result<(), &'static str> {
    assert_copy_debug_eq::<v24::Id>();
    assert_copy_debug_eq::<v24::Property>();
    assert_copy_debug_eq::<v24::OwnProperty>();
    assert_copy_debug_eq::<v24::Object>();
    assert_copy_debug_eq::<v24::Value>();
    assert_copy_debug_eq::<v24::GlobalValue>();
    assert_copy_debug_eq::<v24::Global>();
    assert_copy_debug_eq::<v24::Key>();
    assert_copy_debug_eq::<v24::Dispatch>();
    assert_copy_debug_eq::<v24::ScalarSlot>();
    assert_copy_debug_eq::<v24::SymbolId>();
    assert_hash::<v24::Id>();
    assert_hash::<v24::SymbolId>();
    let _: v23::Dispatch = v24::Dispatch::Native;
    let _: v23::Key = v24::Key::String("fromCodePoint");
    let _: v23::ScalarSlot = v24::ScalarSlot::NumberData(0);
    let _: fn(&str) -> Option<v23::SymbolId> = v24::symbol;
    let _: fn() -> &'static [v23::SymbolId] = v24::symbols;
    Ok(())
}

// check: INTRINSIC-FROM-CODE-POINT-ID-1, INTRINSIC-FROM-CODE-POINT-QUERY-1
#[test]
fn identity_set_and_revision_projections_are_exact() -> Result<(), &'static str> {
    verdict(v24::PROFILE == "locked-realm-bootstrap-v24")?;
    let mut expected: Vec<_> = v23::objects().iter().map(|id| id.name()).collect();
    verdict(expected.len() == 219)?;
    for (_, canonical) in METHODS {
        expected.push(canonical);
        verdict(v23::intrinsic(canonical).is_none())?;
    }
    expected.sort_unstable();
    let ids = v24::objects();
    verdict(ids.len() == 220 && ids.iter().map(|id| id.name()).eq(expected))?;
    for &identity in ids {
        let name = identity.name();
        verdict(v24::intrinsic(name) == Some(identity))?;
        verdict(identity.as_v23() == v23::intrinsic(name))?;
        if let Some(old) = identity.as_v23() {
            verdict(v24::Id::from_v23(old) == identity)?;
        }
        for altered in [
            format!(" {name}"),
            format!("{name}\0"),
            format!("{name}\u{feff}"),
            format!("%{name}%"),
        ] {
            verdict(v24::intrinsic(&altered).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-FROM-CODE-POINT-LIFT-1, INTRINSIC-FROM-CODE-POINT-SHAPE-1
#[test]
fn only_the_string_constructor_gains_a_property() -> Result<(), &'static str> {
    for &old in v23::objects() {
        let lifted = v24::Id::from_v23(old);
        let before = v23::object(old);
        let after = v24::object(lifted);
        verdict(after.prototype == lift_id(before.prototype))?;
        verdict(after.call == before.call && after.construct == before.construct)?;
        verdict(
            after.extensible == before.extensible && v24::scalar_slot(lifted) == v23::scalar_slot(old),
        )?;
        let mut expected: Vec<_> = before.own.iter().map(lift_descriptor).collect();
        if old.name() == OWNER {
            verdict(
                expected
                    .last()
                    .is_some_and(|row| row.key == v24::Key::String("fromCharCode")),
            )?;
            expected.push(data(
                "fromCodePoint",
                v24::Value::Object(id("String.fromCodePoint")?),
            ));
        }
        verdict(after.own == expected)?;
    }
    verdict(v24::own_string(id("String.prototype")?, &utf16("fromCodePoint")).is_none())?;
    let ids = v24::objects();
    let index = ids
        .iter()
        .position(|candidate| candidate.name() == "String.fromCodePoint")
        .ok_or("missing method")?;
    verdict(
        ids[index - 1].name() == "String.fromCharCode"
            && ids[index + 1].name() == "String.prototype",
    )
}

// check: INTRINSIC-FROM-CODE-POINT-ID-1, INTRINSIC-FROM-CODE-POINT-SHAPE-1
#[test]
fn callable_metadata_and_descriptors() -> Result<(), &'static str> {
    for (name, canonical) in METHODS {
        let method = id(canonical)?;
        let row = v24::object(method);
        verdict(row.prototype == Some(id("Function.prototype")?))?;
        verdict(row.call == v24::Dispatch::Native && row.construct == v24::Dispatch::Absent)?;
        verdict(!row.extensible && v24::scalar_slot(method).is_none())?;
        verdict(
            row.own
                == [
                    data("length", v24::Value::NumberBits(0x3ff0_0000_0000_0000)),
                    data("name", v24::Value::String(name)),
                ],
        )?;
        verdict(
            v24::own_string(id(OWNER)?, &utf16(name))
                == Some(&data(name, v24::Value::Object(method))),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-FROM-CODE-POINT-QUERY-1, INTRINSIC-FROM-CODE-POINT-ID-1
#[test]
fn descriptor_queries_match_exact_code_units_on_each_object() -> Result<(), &'static str> {
    for &object in v24::objects() {
        let rows = v24::object(object).own;
        for &symbol in v23::symbols() {
            verdict(
                v24::own_symbol(object, symbol)
                    == rows.iter().find(|r| r.key == v24::Key::Symbol(symbol)),
            )?;
        }
        let names = rows
            .iter()
            .filter_map(|r| match r.key {
                v24::Key::String(name) => Some(name),
                _ => None,
            })
            .chain([
                "fromCodePoint",
                "fromCharCode",
                "name",
                "length",
                "constructor",
                "",
                "FROMCODEPOINT",
                "fromCodePointx",
                "fromCode",
                "fromCODEPoint",
            ]);
        for name in names {
            let units = utf16(name);
            let probe = |query: &[u16]| {
                let expected=rows.iter().find(|r| matches!(r.key,v24::Key::String(k) if k.encode_utf16().eq(query.iter().copied())));
                verdict(v24::own_string(object, query) == expected)
            };
            probe(&units)?;
            for unit in [0, 32, 0x100, 0xfeff, 0xd800, 0xdfff] {
                for position in [0, units.len() / 2, units.len()] {
                    let mut altered = units.clone();
                    altered.insert(position, unit);
                    probe(&altered)?;
                }
            }
            for i in 0..units.len() {
                let mut altered = units.clone();
                altered[i] ^= 0x0100;
                probe(&altered)?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-FROM-CODE-POINT-GLOBALS-1, INTRINSIC-FROM-CODE-POINT-QUERY-1
#[test]
fn globals_protections_and_symbols_match() -> Result<(), &'static str> {
    let globals = v23::initial_globals();
    verdict(
        globals.len() == 30
            && globals
                .iter()
                .map(lift_global)
                .eq(v24::initial_globals().iter().copied()),
    )?;
    verdict(v23::symbols().len() == 13 && v24::symbols() == v23::symbols())?;
    for symbol in v23::symbols() {
        verdict(v24::symbol(symbol.name()) == Some(*symbol))?;
    }
    for name in globals.iter().map(|r| r.name).chain([
        "eval",
        "Function",
        "fromCodePoint",
        "fromCharCode",
        OWNER,
        "",
        "String.fromCodePoint",
        "String.fromCharCode",
    ]) {
        let units = utf16(name);
        verdict(v24::is_protected(&units) == v23::is_protected(&units))?;
        for unit in [0, 32, 0xfeff, 0xd800, 0xdc00] {
            for position in 0..=units.len() {
                let mut altered = units.clone();
                altered.insert(position, unit);
                verdict(v24::is_protected(&altered) == v23::is_protected(&altered))?;
            }
        }
    }
    Ok(())
}
