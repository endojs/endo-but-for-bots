#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v22 as v22;
use pigiron_intrinsic_manifest_v23 as v23;

const METHODS: [(&str, &str); 2] = [
    ("reduce", "Array.prototype.reduce"),
    ("reduceRight", "Array.prototype.reduceRight"),
];
const OWNER: &str = "Array.prototype";

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<v23::Id, &'static str> {
    v23::intrinsic(name).ok_or("specgraph assertion")
}

fn lift_id(id: Option<v22::Id>) -> Option<v23::Id> {
    id.map(v23::Id::from_v22)
}

fn lift_value(value: v22::Value) -> v23::Value {
    match value {
        v22::Value::Undefined => v23::Value::Undefined,
        v22::Value::NumberBits(bits) => v23::Value::NumberBits(bits),
        v22::Value::String(string) => v23::Value::String(string),
        v22::Value::Object(object) => v23::Value::Object(v23::Id::from_v22(object)),
        v22::Value::Symbol(symbol) => v23::Value::Symbol(symbol),
    }
}

fn lift_descriptor(old: &v22::OwnProperty) -> v23::OwnProperty {
    let property = match old.property {
        v22::Property::Data { value, writable } => v23::Property::Data {
            value: lift_value(value),
            writable,
        },
        v22::Property::Accessor { get, set } => v23::Property::Accessor {
            get: lift_id(get),
            set: lift_id(set),
        },
    };
    v23::OwnProperty {
        key: old.key,
        enumerable: old.enumerable,
        configurable: old.configurable,
        property,
    }
}

fn lift_global(old: &v22::Global) -> v23::Global {
    let value = match old.value {
        v22::GlobalValue::Static(value) => v23::GlobalValue::Static(lift_value(value)),
        v22::GlobalValue::CompartmentGlobal => v23::GlobalValue::CompartmentGlobal,
        v22::GlobalValue::CompartmentConstructor => v23::GlobalValue::CompartmentConstructor,
    };
    v23::Global {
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

fn data(key: &'static str, value: v23::Value) -> v23::OwnProperty {
    v23::OwnProperty {
        key: v23::Key::String(key),
        enumerable: false,
        configurable: false,
        property: v23::Property::Data {
            value,
            writable: false,
        },
    }
}

fn assert_copy_debug_eq<T: Clone + Copy + std::fmt::Debug + Eq + PartialEq>() {}
fn assert_hash<T: std::hash::Hash>() {}

// check: INTRINSIC-ARRAY-REDUCTION-API-1
#[test]
fn documented_traits_and_reexport_identities_compile() -> Result<(), &'static str> {
    assert_copy_debug_eq::<v23::Id>();
    assert_copy_debug_eq::<v23::Property>();
    assert_copy_debug_eq::<v23::OwnProperty>();
    assert_copy_debug_eq::<v23::Object>();
    assert_copy_debug_eq::<v23::Value>();
    assert_copy_debug_eq::<v23::GlobalValue>();
    assert_copy_debug_eq::<v23::Global>();
    assert_copy_debug_eq::<v23::Key>();
    assert_copy_debug_eq::<v23::Dispatch>();
    assert_copy_debug_eq::<v23::ScalarSlot>();
    assert_copy_debug_eq::<v23::SymbolId>();
    assert_hash::<v23::Id>();
    assert_hash::<v23::SymbolId>();
    let _: v22::Dispatch = v23::Dispatch::Native;
    let _: v22::Key = v23::Key::String("reduce");
    let _: v22::ScalarSlot = v23::ScalarSlot::NumberData(0);
    let _: fn(&str) -> Option<v22::SymbolId> = v23::symbol;
    let _: fn() -> &'static [v22::SymbolId] = v23::symbols;
    Ok(())
}

// check: INTRINSIC-ARRAY-REDUCTION-ID-1, INTRINSIC-ARRAY-REDUCTION-API-1
#[test]
fn identity_set_and_revision_projections_are_exact() -> Result<(), &'static str> {
    verdict(v23::PROFILE == "locked-realm-bootstrap-v23")?;
    let mut expected: Vec<_> = v22::objects().iter().map(|id| id.name()).collect();
    verdict(expected.len() == 217)?;
    for (_, canonical) in METHODS {
        expected.push(canonical);
        verdict(v22::intrinsic(canonical).is_none())?;
    }
    expected.sort_unstable();
    let ids = v23::objects();
    verdict(ids.len() == 219 && ids.iter().map(|id| id.name()).eq(expected))?;
    for &identity in ids {
        let name = identity.name();
        verdict(v23::intrinsic(name) == Some(identity))?;
        verdict(identity.as_v22() == v22::intrinsic(name))?;
        if let Some(old) = identity.as_v22() {
            verdict(v23::Id::from_v22(old) == identity)?;
        }
        for altered in [
            format!(" {name}"),
            format!("{name}\0"),
            format!("{name}\u{feff}"),
            format!("%{name}%"),
        ] {
            verdict(v23::intrinsic(&altered).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRAY-REDUCTION-ID-1, INTRINSIC-ARRAY-REDUCTION-SHAPE-1
#[test]
fn only_the_two_named_owner_edges_change() -> Result<(), &'static str> {
    for &old in v22::objects() {
        let id = v23::Id::from_v22(old);
        let before = v22::object(old);
        let after = v23::object(id);
        verdict(after.prototype == lift_id(before.prototype))?;
        verdict(after.call == before.call && after.construct == before.construct)?;
        verdict(
            after.extensible == before.extensible && v23::scalar_slot(id) == v22::scalar_slot(old),
        )?;
        let mut expected: Vec<_> = before.own.iter().map(lift_descriptor).collect();
        if old.name() == OWNER {
            let position = expected
                .iter()
                .position(|row| row.key == v23::Key::String("some"))
                .ok_or("missing some")?;
            for (offset, (name, canonical)) in METHODS.iter().enumerate() {
                expected.insert(
                    position + offset,
                    data(
                        name,
                        v23::Value::Object(v23::intrinsic(canonical).ok_or("missing reducer")?),
                    ),
                );
            }
        }
        verdict(after.own == expected)?;
    }
    let mut keys: Vec<_> = [
        "length",
        "constructor",
        "entries",
        "every",
        "filter",
        "forEach",
        "join",
        "keys",
        "map",
        "pop",
        "push",
        "reduce",
        "reduceRight",
        "some",
        "values",
    ]
    .into_iter()
    .map(v23::Key::String)
    .collect();
    let iterator = v23::symbol("iterator").ok_or("missing iterator")?;
    keys.push(v23::Key::Symbol(iterator));
    let owner = id(OWNER)?;
    verdict(v23::object(owner).own.iter().map(|row| row.key).eq(keys))?;
    let alias = v23::own_symbol(owner, iterator).ok_or("missing @@iterator")?;
    verdict(
        alias.property
            == data("values", v23::Value::Object(id("Array.prototype.values")?)).property,
    )
}

// check: INTRINSIC-ARRAY-REDUCTION-ID-1, INTRINSIC-ARRAY-REDUCTION-SHAPE-1
#[test]
fn callable_metadata_and_descriptors() -> Result<(), &'static str> {
    for (name, canonical) in METHODS {
        let method = id(canonical)?;
        let row = v23::object(method);
        verdict(row.prototype == Some(id("Function.prototype")?))?;
        verdict(row.call == v23::Dispatch::Native && row.construct == v23::Dispatch::Absent)?;
        verdict(!row.extensible && v23::scalar_slot(method).is_none())?;
        verdict(
            row.own
                == [
                    data("length", v23::Value::NumberBits(0x3ff0_0000_0000_0000)),
                    data("name", v23::Value::String(name)),
                ],
        )?;
        verdict(
            v23::own_string(id(OWNER)?, &utf16(name))
                == Some(&data(name, v23::Value::Object(method))),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-ARRAY-REDUCTION-API-1, INTRINSIC-ARRAY-REDUCTION-ID-1
#[test]
fn descriptor_queries_match_exact_code_units_on_each_object() -> Result<(), &'static str> {
    for &object in v23::objects() {
        let rows = v23::object(object).own;
        for &symbol in v22::symbols() {
            verdict(
                v23::own_symbol(object, symbol)
                    == rows.iter().find(|r| r.key == v23::Key::Symbol(symbol)),
            )?;
        }
        let names = rows
            .iter()
            .filter_map(|r| match r.key {
                v23::Key::String(name) => Some(name),
                _ => None,
            })
            .chain([
                "reduce",
                "reduceRight",
                "name",
                "length",
                "constructor",
                "",
                "REDUCE",
                "reduceRightx",
                "reduc",
                "reduceRIGHT",
            ]);
        for name in names {
            let units = utf16(name);
            let probe = |query: &[u16]| {
                let expected=rows.iter().find(|r| matches!(r.key,v23::Key::String(k) if k.encode_utf16().eq(query.iter().copied())));
                verdict(v23::own_string(object, query) == expected)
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

// check: INTRINSIC-ARRAY-REDUCTION-ID-1, INTRINSIC-ARRAY-REDUCTION-API-1
#[test]
fn globals_protections_and_symbols_match() -> Result<(), &'static str> {
    let globals = v22::initial_globals();
    verdict(
        globals.len() == 30
            && globals
                .iter()
                .map(lift_global)
                .eq(v23::initial_globals().iter().copied()),
    )?;
    verdict(v22::symbols().len() == 13 && v23::symbols() == v22::symbols())?;
    for symbol in v22::symbols() {
        verdict(v23::symbol(symbol.name()) == Some(*symbol))?;
    }
    for name in globals.iter().map(|r| r.name).chain([
        "eval",
        "Function",
        "reduce",
        "reduceRight",
        OWNER,
        "",
        "Array.prototype.reduce",
        "Array.prototype.reduceRight",
    ]) {
        let units = utf16(name);
        verdict(v23::is_protected(&units) == v22::is_protected(&units))?;
        for unit in [0, 32, 0xfeff, 0xd800, 0xdc00] {
            for position in 0..=units.len() {
                let mut altered = units.clone();
                altered.insert(position, unit);
                verdict(v23::is_protected(&altered) == v22::is_protected(&altered))?;
            }
        }
    }
    Ok(())
}
