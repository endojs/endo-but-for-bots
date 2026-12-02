#![forbid(unsafe_code)]

use current::{Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value};
use pigiron_intrinsic_manifest_v11 as previous;
use pigiron_intrinsic_manifest_v12 as current;

const METHODS: [(&str, &str); 7] = [
    ("difference", "Set.prototype.difference"),
    ("intersection", "Set.prototype.intersection"),
    ("isDisjointFrom", "Set.prototype.isDisjointFrom"),
    ("isSubsetOf", "Set.prototype.isSubsetOf"),
    ("isSupersetOf", "Set.prototype.isSupersetOf"),
    ("symmetricDifference", "Set.prototype.symmetricDifference"),
    ("union", "Set.prototype.union"),
];

const SET_KEYS: [&str; 17] = [
    "constructor",
    "add",
    "clear",
    "delete",
    "difference",
    "entries",
    "forEach",
    "has",
    "intersection",
    "isDisjointFrom",
    "isSubsetOf",
    "isSupersetOf",
    "keys",
    "size",
    "symmetricDifference",
    "union",
    "values",
];

type Check = Result<(), &'static str>;

fn check(condition: bool) -> Check {
    condition.then_some(()).ok_or("specgraph assertion")
}

fn text_key(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn lift_value(value: previous::Value) -> Value {
    match value {
        previous::Value::Undefined => Value::Undefined,
        previous::Value::NumberBits(bits) => Value::NumberBits(bits),
        previous::Value::String(text) => Value::String(text),
        previous::Value::Object(id) => Value::Object(Id::from_v11(id)),
        previous::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_property(entry: &previous::OwnProperty) -> OwnProperty {
    let property = match entry.property {
        previous::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        previous::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v11),
            set: set.map(Id::from_v11),
        },
    };
    OwnProperty {
        key: entry.key,
        enumerable: entry.enumerable,
        configurable: entry.configurable,
        property,
    }
}

fn frozen_data(name: &'static str, value: Value) -> OwnProperty {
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

fn lift_global(entry: &previous::Global) -> Global {
    let value = match entry.value {
        previous::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        previous::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        previous::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: entry.name,
        value,
        writable: entry.writable,
        enumerable: entry.enumerable,
        configurable: entry.configurable,
    }
}

fn names_to_probe(name: &str) -> Vec<String> {
    let mut probes = vec![
        name.to_owned(),
        name.to_ascii_lowercase(),
        name.to_ascii_uppercase(),
        format!("{name}\0"),
        format!("\u{feff}{name}"),
        format!(" {name}"),
        format!("{name} "),
        format!("%{name}%"),
        format!("{name}é"),
    ];
    probes.extend(
        name.char_indices()
            .map(|(offset, _)| name[..offset].to_owned()),
    );
    probes
}

fn utf16_to_probe(name: &str) -> Vec<Vec<u16>> {
    let exact = text_key(name);
    let mut probes: Vec<_> = names_to_probe(name).iter().map(|s| text_key(s)).collect();
    for code_unit in [0, 0xd800, 0xdfff, 0xfeff] {
        for index in 0..=exact.len() {
            let mut variant = exact.clone();
            variant.insert(index, code_unit);
            probes.push(variant);
        }
    }
    probes
}

// check: INTRINSIC-V12-ID-1
#[test]
fn profile_id_inventory_and_bridge() -> Result<(), &'static str> {
    check(current::PROFILE == "locked-realm-bootstrap-v12")?;
    let mut expected: Vec<_> = previous::objects().iter().map(|id| id.name()).collect();
    expected.extend(METHODS.map(|(_, canonical)| canonical));
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let actual: Vec<_> = current::objects().iter().map(|id| id.name()).collect();
    check(actual == expected)?;
    for &old_id in previous::objects() {
        let id = Id::from_v11(old_id);
        check(id.as_v11() == Some(old_id))?;
        check(id.name() == old_id.name())?;
        check(current::intrinsic(old_id.name()) == Some(id))?;
        check(current::objects().contains(&id))?;
    }
    for (_, canonical) in METHODS {
        let id = current::intrinsic(canonical).ok_or("specgraph assertion")?;
        check(id.name() == canonical && id.as_v11().is_none())?;
        check(current::objects().contains(&id))?;
        check(previous::intrinsic(canonical).is_none())?;
    }
    for &id in current::objects() {
        check(current::intrinsic(id.name()) == Some(id))?;
        if let Some(previous_id) = id.as_v11() {
            check(Id::from_v11(previous_id) == id)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-ID-1, INTRINSIC-V12-SHAPE-1
#[test]
fn exact_canonical_and_symbol_lookup() -> Result<(), &'static str> {
    let expected_ids: Vec<_> = previous::objects()
        .iter()
        .map(|&id| (id.name(), Id::from_v11(id)))
        .chain(
            METHODS
                .into_iter()
                .filter_map(|(_, name)| current::intrinsic(name).map(|id| (name, id))),
        )
        .collect();
    check(expected_ids.len() == previous::objects().len() + METHODS.len())?;
    for probe in expected_ids
        .iter()
        .flat_map(|(name, _)| names_to_probe(name))
        .chain(
            [
                "Set.prototype.keys",
                "Set.prototype[@@iterator]",
                "Set.prototype[Symbol.iterator]",
            ]
            .map(String::from),
        )
    {
        let expected = expected_ids
            .iter()
            .find(|(name, _)| *name == probe)
            .map(|(_, id)| *id);
        check(current::intrinsic(&probe) == expected)?;
    }

    check(current::symbols() == previous::symbols())?;
    for symbol in previous::symbols() {
        let name = symbol.name();
        for probe in names_to_probe(name).into_iter().chain([
            format!("Symbol.{name}"),
            format!("Symbol({name})"),
            format!("@@{name}"),
            format!("[@@{name}]"),
        ]) {
            let expected = previous::symbols()
                .iter()
                .copied()
                .find(|id| id.name() == probe);
            check(current::symbol(&probe) == expected)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-SHAPE-1
#[test]
fn lifted_descriptors_metadata_and_edges() -> Result<(), &'static str> {
    for &old_id in previous::objects() {
        let id = Id::from_v11(old_id);
        let old = previous::object(old_id);
        let actual = current::object(id);
        check(actual.prototype == old.prototype.map(Id::from_v11))?;
        check(actual.call == old.call)?;
        check(actual.construct == old.construct)?;
        check(actual.extensible == old.extensible)?;
        check(current::scalar_slot(id) == previous::scalar_slot(old_id))?;
        let expected: Vec<_> = old.own.iter().map(lift_property).collect();
        if old_id.name() == "Set.prototype" {
            let retained: Vec<_> = actual
                .own
                .iter()
                .copied()
                .filter(|entry| !METHODS.iter().any(|(key, _)| entry.key == Key::String(key)))
                .collect();
            check(retained == expected)?;
        } else {
            check(actual.own == expected)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-SHAPE-1
#[test]
fn set_prototype_order_aliases_and_accessors() -> Result<(), &'static str> {
    let set = current::intrinsic("Set").ok_or("specgraph assertion")?;
    let prototype = current::intrinsic("Set.prototype").ok_or("specgraph assertion")?;
    let iterator = current::symbol("iterator").ok_or("specgraph assertion")?;
    let tag = current::symbol("toStringTag").ok_or("specgraph assertion")?;
    let species = current::symbol("species").ok_or("specgraph assertion")?;
    let expected: Vec<_> = SET_KEYS
        .into_iter()
        .map(Key::String)
        .chain([Key::Symbol(iterator), Key::Symbol(tag)])
        .collect();
    let actual: Vec<_> = current::object(prototype)
        .own
        .iter()
        .map(|e| e.key)
        .collect();
    check(actual == expected)?;

    let values = current::intrinsic("Set.prototype.values").ok_or("specgraph assertion")?;
    for name in ["values", "keys"] {
        check(
            current::own_string(prototype, &text_key(name))
                == Some(&frozen_data(name, Value::Object(values))),
        )?;
    }
    let mut iterator_alias = frozen_data("values", Value::Object(values));
    iterator_alias.key = Key::Symbol(iterator);
    check(current::own_symbol(prototype, iterator) == Some(&iterator_alias))?;

    let size_getter = current::intrinsic("Set.prototype.get size").ok_or("specgraph assertion")?;
    let species_getter = current::intrinsic("Set.get [@@species]").ok_or("specgraph assertion")?;
    for (actual, key, get) in [
        (
            current::own_string(prototype, &text_key("size")),
            Key::String("size"),
            size_getter,
        ),
        (
            current::own_symbol(set, species),
            Key::Symbol(species),
            species_getter,
        ),
    ] {
        check(
            actual
                == Some(&OwnProperty {
                    key,
                    enumerable: false,
                    configurable: false,
                    property: Property::Accessor {
                        get: Some(get),
                        set: None,
                    },
                }),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-V12-ID-1, INTRINSIC-V12-SHAPE-1
#[test]
fn composition_functions_are_distinct_and_frozen() -> Result<(), &'static str> {
    let function = current::intrinsic("Function.prototype").ok_or("specgraph assertion")?;
    let prototype = current::intrinsic("Set.prototype").ok_or("specgraph assertion")?;
    let old_prototype = prototype.as_v11().ok_or("specgraph assertion")?;
    let mut seen = Vec::new();
    for (method, canonical) in METHODS {
        let id = current::intrinsic(canonical).ok_or("specgraph assertion")?;
        check(!seen.contains(&id))?;
        seen.push(id);
        check(
            current::own_string(prototype, &text_key(method))
                == Some(&frozen_data(method, Value::Object(id))),
        )?;
        check(previous::own_string(old_prototype, &text_key(method)).is_none())?;
        let actual = current::object(id);
        check(actual.prototype == Some(function))?;
        check(actual.call == Dispatch::Native && actual.construct == Dispatch::Absent)?;
        check(!actual.extensible && current::scalar_slot(id).is_none())?;
        check(
            actual.own
                == [
                    frozen_data("length", Value::NumberBits(1f64.to_bits())),
                    frozen_data("name", Value::String(method)),
                ],
        )?;
    }
    Ok(())
}

fn expected_properties(id: Id) -> Result<Vec<OwnProperty>, &'static str> {
    if let Some(old_id) = id.as_v11() {
        let mut own: Vec<_> = previous::object(old_id)
            .own
            .iter()
            .map(lift_property)
            .collect();
        if id.name() == "Set.prototype" {
            for (method, canonical) in METHODS {
                let function = current::intrinsic(canonical).ok_or("specgraph assertion")?;
                own.push(frozen_data(method, Value::Object(function)));
            }
        }
        return Ok(own);
    }
    let (method, _) = METHODS
        .iter()
        .find(|(_, canonical)| *canonical == id.name())
        .ok_or("specgraph assertion")?;
    Ok(vec![
        frozen_data("length", Value::NumberBits(1f64.to_bits())),
        frozen_data("name", Value::String(method)),
    ])
}

// check: INTRINSIC-V12-SHAPE-1
#[test]
fn exact_utf16_and_symbol_property_queries() -> Result<(), &'static str> {
    for &id in current::objects() {
        let expected = expected_properties(id)?;
        let mut probes = vec![vec![], vec![0], vec![0xd800], vec![0xdfff], vec![0xfeff]];
        for entry in &expected {
            if let Key::String(name) = entry.key {
                probes.extend(utf16_to_probe(name));
            }
        }
        for &symbol in previous::symbols() {
            let name = symbol.name();
            probes.extend(
                [
                    name.to_owned(),
                    format!("Symbol.{name}"),
                    format!("@@{name}"),
                    format!("[@@{name}]"),
                ]
                .iter()
                .map(|s| text_key(s)),
            );
            let descriptor = expected
                .iter()
                .find(|entry| entry.key == Key::Symbol(symbol));
            check(current::own_symbol(id, symbol) == descriptor)?;
        }
        probes.sort_unstable();
        probes.dedup();
        for probe in probes {
            let descriptor = expected.iter().find(|entry| match entry.key {
                Key::String(name) => name.encode_utf16().eq(probe.iter().copied()),
                Key::Symbol(_) => false,
            });
            check(current::own_string(id, &probe) == descriptor)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-GLOBALS-1
#[test]
fn global_recipes_and_exact_protected_queries() -> Result<(), &'static str> {
    let expected: Vec<_> = previous::initial_globals()
        .iter()
        .map(lift_global)
        .collect();
    check(current::initial_globals() == expected)?;
    let set = current::intrinsic("Set").ok_or("specgraph assertion")?;
    check(
        current::initial_globals()
            .iter()
            .find(|entry| entry.name == "Set")
            == Some(&Global {
                name: "Set",
                value: GlobalValue::Static(Value::Object(set)),
                writable: false,
                enumerable: false,
                configurable: false,
            }),
    )?;

    let names = expected
        .iter()
        .map(|entry| entry.name)
        .chain(["eval", "Function"]);
    for probe in names.flat_map(utf16_to_probe).chain(
        METHODS
            .into_iter()
            .flat_map(|(name, canonical)| [text_key(name), text_key(canonical)]),
    ) {
        check(current::is_protected(&probe) == previous::is_protected(&probe))?;
    }
    check(current::is_protected(&text_key("Set")))?;
    Ok(())
}

fn closed_edge(id: Id) -> Check {
    check(current::objects().contains(&id))?;
    check(current::intrinsic(id.name()) == Some(id))?;
    if let Some(old_id) = id.as_v11() {
        check(current::object(id).call == previous::object(old_id).call)?;
        check(current::object(id).construct == previous::object(old_id).construct)?;
    } else {
        check(current::object(id).call == Dispatch::Native)?;
        check(current::object(id).construct == Dispatch::Absent)?;
    }
    Ok(())
}

fn closed_value(value: Value) -> Check {
    match value {
        Value::Object(id) => closed_edge(id),
        Value::Symbol(symbol) => check(current::symbols().contains(&symbol)),
        Value::Undefined | Value::NumberBits(_) | Value::String(_) => Ok(()),
    }
}

// check: INTRINSIC-V12-GLOBALS-1
#[test]
fn complete_graph_is_closed() -> Result<(), &'static str> {
    for &id in current::objects() {
        let object = current::object(id);
        if let Some(prototype) = object.prototype {
            closed_edge(prototype)?;
        }
        for entry in object.own {
            if let Key::Symbol(symbol) = entry.key {
                check(current::symbols().contains(&symbol))?;
            }
            match entry.property {
                Property::Data { value, .. } => closed_value(value)?,
                Property::Accessor { get, set } => {
                    for accessor in get.into_iter().chain(set) {
                        closed_edge(accessor)?;
                    }
                }
            }
        }
    }
    for recipe in current::initial_globals() {
        if let GlobalValue::Static(value) = recipe.value {
            closed_value(value)?;
        }
    }
    Ok(())
}
