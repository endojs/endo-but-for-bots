#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, DefaultHasher};

use pigiron_intrinsic_manifest_v6 as v6;
use pigiron_intrinsic_manifest_v7 as v7;
use v7::{Dispatch, Global, GlobalValue, Id, Key, Object, OwnProperty, Property, Value};

type IdSet = HashSet<Id, BuildHasherDefault<DefaultHasher>>;

const CONSTANTS: [(&str, u64); 8] = [
    ("E", 0x4005_bf0a_8b14_5769),
    ("LN10", 0x4002_6bb1_bbb5_5516),
    ("LN2", 0x3fe6_2e42_fefa_39ef),
    ("LOG10E", 0x3fdb_cb7b_1526_e50e),
    ("LOG2E", 0x3ff7_1547_652b_82fe),
    ("PI", 0x4009_21fb_5444_2d18),
    ("SQRT1_2", 0x3fe6_a09e_667f_3bcd),
    ("SQRT2", 0x3ff6_a09e_667f_3bcd),
];

const ONE: u64 = 0x3ff0_0000_0000_0000;
const TWO: u64 = 0x4000_0000_0000_0000;

const METHODS: [(&str, &str, u64); 13] = [
    ("abs", "Math.abs", ONE),
    ("ceil", "Math.ceil", ONE),
    ("clz32", "Math.clz32", ONE),
    ("floor", "Math.floor", ONE),
    ("fround", "Math.fround", ONE),
    ("f16round", "Math.f16round", ONE),
    ("imul", "Math.imul", TWO),
    ("max", "Math.max", TWO),
    ("min", "Math.min", TWO),
    ("round", "Math.round", ONE),
    ("sign", "Math.sign", ONE),
    ("sqrt", "Math.sqrt", ONE),
    ("trunc", "Math.trunc", ONE),
];

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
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

fn lift_value(value: v6::Value) -> Value {
    match value {
        v6::Value::Undefined => Value::Undefined,
        v6::Value::NumberBits(bits) => Value::NumberBits(bits),
        v6::Value::String(name) => Value::String(name),
        v6::Value::Object(id) => Value::Object(Id::from_v6(id)),
        v6::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_own(own: &v6::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v6::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v6::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v6),
            set: set.map(Id::from_v6),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

fn lift_global(global: &v6::Global) -> Global {
    let value = match global.value {
        v6::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v6::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v6::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: global.name,
        value,
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

fn queries_match(id: Id, own: &[OwnProperty]) -> bool {
    own.iter().all(|descriptor| {
        let result = match descriptor.key {
            Key::String(key) => v7::own_string(id, &utf16(key)),
            Key::Symbol(key) => v7::own_symbol(id, key),
        };
        result == Some(descriptor)
    })
}

fn shape_matches(
    actual: &Object,
    prototype: Option<Id>,
    call: Dispatch,
    construct: Dispatch,
    extensible: bool,
    own: &[OwnProperty],
) -> bool {
    actual.prototype == prototype
        && actual.call == call
        && actual.construct == construct
        && actual.extensible == extensible
        && actual.own == own
}

fn is_canonical(id: Id, objects: &IdSet) -> bool {
    v7::intrinsic(id.name()) == Some(id) && objects.contains(&id)
}

fn value_edges_close(value: Value, objects: &IdSet) -> bool {
    match value {
        Value::Object(id) => is_canonical(id, objects),
        Value::Symbol(id) => v7::symbols().contains(&id) && v7::symbol(id.name()) == Some(id),
        Value::Undefined | Value::String(_) | Value::NumberBits(_) => true,
    }
}

// check: INTRINSIC-V7-ID-1
#[test]
fn canonical_names_are_a_byte_sorted_disjoint_extension() -> Result<(), &'static str> {
    let predecessors = v6::objects();
    let new_names = ["Math"].into_iter().chain(METHODS.map(|(_, name, _)| name));
    let mut expected: Vec<_> = predecessors
        .iter()
        .map(|id| id.name())
        .chain(new_names.clone())
        .collect();
    expected.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));

    let actual = v7::objects();
    let identities: IdSet = actual.iter().copied().collect();
    verdict(v7::PROFILE == "locked-realm-bootstrap-v7")?;
    verdict(actual.iter().map(|id| id.name()).eq(expected))?;
    verdict(identities.len() == actual.len())?;
    verdict(actual.iter().all(|id| is_canonical(*id, &identities)))?;

    for predecessor in predecessors {
        let lifted = Id::from_v6(*predecessor);
        verdict(lifted.as_v6() == Some(*predecessor))?;
        verdict(lifted.name() == predecessor.name())?;
        verdict(is_canonical(lifted, &identities))?;
    }
    for name in new_names {
        let id = v7::intrinsic(name).ok_or("specgraph assertion")?;
        verdict(id.as_v6().is_none() && v6::intrinsic(name).is_none())?;
    }
    for name in [
        "math",
        "Math.MAX",
        "Math.max\0",
        "\u{feff}Math",
        "Math ",
        "Math.random",
        "Math.hypot",
    ] {
        verdict(v7::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V7-SHAPE-1
#[test]
fn math_has_exact_frozen_descriptors_in_order() -> Result<(), &'static str> {
    let math = v7::intrinsic("Math").ok_or("specgraph assertion")?;
    let prototype = v7::intrinsic("Object.prototype").ok_or("specgraph assertion")?;
    let tag = v6::symbol("toStringTag").ok_or("missing predecessor well-known symbol")?;

    let mut expected: Vec<_> = CONSTANTS
        .into_iter()
        .map(|(key, bits)| frozen(Key::String(key), Value::NumberBits(bits)))
        .collect();
    for (key, name, _) in METHODS {
        let method = v7::intrinsic(name).ok_or("specgraph assertion")?;
        expected.push(frozen(Key::String(key), Value::Object(method)));
    }
    expected.push(frozen(Key::Symbol(tag), Value::String("Math")));

    verdict(shape_matches(
        v7::object(math),
        Some(prototype),
        Dispatch::Absent,
        Dispatch::Absent,
        false,
        &expected,
    ))?;
    verdict(queries_match(math, &expected))?;
    for key in [
        "toString",
        "random",
        "hypot",
        "toStringTag",
        "pi",
        "PI\0",
        "\u{feff}PI",
    ] {
        verdict(v7::own_string(math, &utf16(key)).is_none())?;
    }
    for key in [0xd800_u16, 0xdfff] {
        verdict(v7::own_string(math, &[key]).is_none())?;
    }
    for key in v6::symbols().iter().copied().filter(|key| *key != tag) {
        verdict(v7::own_symbol(math, key).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V7-SHAPE-1
#[test]
fn every_math_method_has_only_frozen_length_and_name() -> Result<(), &'static str> {
    let prototype = v7::intrinsic("Function.prototype").ok_or("specgraph assertion")?;
    for (key, name, bits) in METHODS {
        let method = v7::intrinsic(name).ok_or("specgraph assertion")?;
        let expected = [
            frozen(Key::String("length"), Value::NumberBits(bits)),
            frozen(Key::String("name"), Value::String(key)),
        ];
        verdict(shape_matches(
            v7::object(method),
            Some(prototype),
            Dispatch::Native,
            Dispatch::Absent,
            false,
            &expected,
        ))?;
        verdict(queries_match(method, &expected))?;
        for absent in ["call", "prototype", "Name", "length\0", "\u{feff}name"] {
            verdict(v7::own_string(method, &utf16(absent)).is_none())?;
        }
        for symbol in v6::symbols() {
            verdict(v7::own_symbol(method, *symbol).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V7-GRAPH-1
#[test]
fn all_predecessor_rows_are_lifted_without_changes() -> Result<(), &'static str> {
    for predecessor in v6::objects().iter().copied() {
        let id = Id::from_v6(predecessor);
        let previous = v6::object(predecessor);
        let own: Vec<_> = previous.own.iter().map(lift_own).collect();
        verdict(shape_matches(
            v7::object(id),
            previous.prototype.map(Id::from_v6),
            previous.call,
            previous.construct,
            previous.extensible,
            &own,
        ))?;
        verdict(queries_match(id, &own))?;
    }
    Ok(())
}

// check: INTRINSIC-V7-GRAPH-1, INTRINSIC-V7-ID-1
#[test]
fn every_edge_resolves_to_the_same_canonical_identity() -> Result<(), &'static str> {
    let objects: IdSet = v7::objects().iter().copied().collect();
    for id in v7::objects() {
        let row = v7::object(*id);
        if let Some(prototype) = row.prototype {
            verdict(is_canonical(prototype, &objects))?;
        }
        for descriptor in row.own {
            match descriptor.property {
                Property::Data { value, .. } => verdict(value_edges_close(value, &objects))?,
                Property::Accessor { get, set } => {
                    for accessor in get.into_iter().chain(set) {
                        verdict(is_canonical(accessor, &objects))?;
                    }
                }
            }
        }
    }
    for global in v7::initial_globals() {
        if let GlobalValue::Static(value) = global.value {
            verdict(value_edges_close(value, &objects))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V7-GLOBALS-1
#[test]
fn initial_globals_add_math_between_map_and_object() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v6::initial_globals().iter().map(lift_global).collect();
    let index = expected
        .windows(2)
        .position(|pair| pair[0].name == "Map" && pair[1].name == "Object")
        .ok_or("missing predecessor global boundary")?
        + 1;
    let math = v7::intrinsic("Math").ok_or("specgraph assertion")?;
    expected.insert(
        index,
        Global {
            name: "Math",
            value: GlobalValue::Static(Value::Object(math)),
            writable: false,
            enumerable: false,
            configurable: false,
        },
    );
    verdict(v7::initial_globals() == expected)
}

// check: INTRINSIC-V7-GLOBALS-1
#[test]
fn protected_names_extend_v6_only_with_exact_utf16_math() -> Result<(), &'static str> {
    verdict(!v6::is_protected(&utf16("Math")))?;
    verdict(v7::is_protected(&utf16("Math")))?;
    for name in v6::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain(v6::objects().iter().map(|id| id.name()))
        .chain(METHODS.map(|(_, name, _)| name))
        .chain([
            "",
            "math",
            "MATH",
            "Math\0",
            " Math",
            "Math ",
            "\u{feff}Math",
            "Math\u{1f4a1}",
        ])
    {
        let units = utf16(name);
        verdict(v7::is_protected(&units) == v6::is_protected(&units))?;
    }
    for units in [
        [0xd800, 0x61, 0x74, 0x68],
        [0x4d, 0xdfff, 0x74, 0x68],
        [0x4d, 0x61, 0x74, 0x00],
    ] {
        verdict(v7::is_protected(&units) == v6::is_protected(&units))?;
    }
    verdict(!v7::is_protected(&utf16("math")) && !v7::is_protected(&utf16("Math\0")))
}

// check: INTRINSIC-V7-GLOBALS-1
#[test]
fn well_known_symbol_tokens_names_and_order_agree_with_v6() -> Result<(), &'static str> {
    verdict(v7::symbols() == v6::symbols())?;
    for id in v6::symbols() {
        let name = id.name();
        verdict(v7::symbol(name) == Some(*id))?;
        for variant in [
            format!("Symbol.{name}"),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            format!("{name} "),
        ] {
            verdict(v7::symbol(&variant) == v6::symbol(&variant))?;
        }
    }
    for name in ["", "Math", "tostringtag", "not-a-symbol"] {
        verdict(v7::symbol(name) == v6::symbol(name))?;
    }
    Ok(())
}

// This consumer entry point is also run as an ordinary wasm32-wasip1 binary.
// Its linked imports are checked separately from the Rust test harness.
// check: INTRINSIC-V7-HOST-1
#[test]
fn metadata_can_be_consumed_without_host_services() -> Result<(), &'static str> {
    canonical_names_are_a_byte_sorted_disjoint_extension()?;
    math_has_exact_frozen_descriptors_in_order()?;
    every_math_method_has_only_frozen_length_and_name()?;
    all_predecessor_rows_are_lifted_without_changes()?;
    every_edge_resolves_to_the_same_canonical_identity()?;
    initial_globals_add_math_between_map_and_object()?;
    protected_names_extend_v6_only_with_exact_utf16_math()?;
    well_known_symbol_tokens_names_and_order_agree_with_v6()
}
