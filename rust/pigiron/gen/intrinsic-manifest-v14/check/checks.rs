#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v13 as v13;
use pigiron_intrinsic_manifest_v14 as v14;
use v14::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};

const METHODS: [(&str, &str); 2] = [("Promise.allSettled", "allSettled"), ("Promise.any", "any")];
const ASSERTION: &str = "specgraph assertion";

fn verify(condition: bool) -> Result<(), &'static str> {
    if condition {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn lift_value(value: v13::Value) -> Value {
    match value {
        v13::Value::Undefined => Value::Undefined,
        v13::Value::NumberBits(bits) => Value::NumberBits(bits),
        v13::Value::String(string) => Value::String(string),
        v13::Value::Object(id) => Value::Object(Id::from_v13(id)),
        v13::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(entry: &v13::OwnProperty) -> OwnProperty {
    let property = match entry.property {
        v13::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v13::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v13),
            set: set.map(Id::from_v13),
        },
    };
    OwnProperty {
        key: entry.key,
        enumerable: entry.enumerable,
        configurable: entry.configurable,
        property,
    }
}

fn frozen(key: &'static str, value: Value) -> OwnProperty {
    OwnProperty {
        key: Key::String(key),
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    }
}

fn registered(name: &str) -> Result<Id, &'static str> {
    v14::intrinsic(name).ok_or(ASSERTION)
}

fn lookup_string(mut id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    // A finite manifest cannot have a longer acyclic path than its object list.
    for _ in v14::objects() {
        if let Some(entry) = v14::own_string(id, key) {
            return Some(entry);
        }
        id = v14::object(id).prototype?;
    }
    None
}

// check: INTRINSIC-V14-ID-1
#[test]
fn enumeration_and_predecessor_round_trips() -> Result<(), &'static str> {
    verify(v14::PROFILE == "locked-realm-bootstrap-v14")?;
    let mut names: Vec<_> = v13::objects().iter().map(|id| id.name()).collect();
    names.extend(METHODS.iter().map(|(name, _)| *name));
    names.sort_unstable();
    verify(v14::objects().iter().map(|id| id.name()).eq(names))?;

    for &previous in v13::objects() {
        let lifted = Id::from_v13(previous);
        verify(lifted.name() == previous.name())?;
        verify(lifted.as_v13() == Some(previous))?;
        verify(v14::intrinsic(previous.name()) == Some(lifted))?;
    }
    for &current in v14::objects() {
        verify(v14::intrinsic(current.name()) == Some(current))?;
        let expected = v13::intrinsic(current.name());
        verify(current.as_v13() == expected)?;
        match expected {
            Some(previous) => verify(Id::from_v13(previous) == current)?,
            None => verify(METHODS.iter().any(|(name, _)| *name == current.name()))?,
        }
    }
    verify(registered(METHODS[0].0)? != registered(METHODS[1].0)?)
}

// check: INTRINSIC-V14-ID-1, INTRINSIC-V14-SHAPE-1
#[test]
fn lookups_require_exact_spellings() -> Result<(), &'static str> {
    let promise = registered("Promise")?;
    for name in [
        "Promise.allsettled",
        "Promise.Any",
        "\u{feff}Promise.allSettled",
        "\u{feff}Promise.any",
        "Promise.allSettled\0",
        "Promise.any\0",
        "Promise.prototype.allSettled",
        "Promise.prototype.any",
        "%Promise.allSettled%",
        "%Promise.any%",
        "Map.prototype[@@iterator]",
        "Set.prototype.keys",
        "Set.prototype[@@iterator]",
    ] {
        verify(v14::intrinsic(name).is_none())?;
    }
    for key in [
        "allsettled",
        "Any",
        "\u{feff}allSettled",
        "\u{feff}any",
        "allSettled\0",
        "any\0",
        "Symbol.species",
        "[@@species]",
    ] {
        verify(v14::own_string(promise, &utf16(key)).is_none())?;
    }
    for (_, key) in METHODS {
        for surrogate in [0xd800, 0xdc00] {
            let mut units = utf16(key);
            units.push(surrogate);
            verify(v14::own_string(promise, &units).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V14-SHAPE-1
#[test]
fn promise_constructor_and_new_functions() -> Result<(), &'static str> {
    let promise = registered("Promise")?;
    let function_proto = registered("Function.prototype")?;
    let species = v13::symbol("species")
        .or_else(|| v13::symbol("Symbol.species"))
        .ok_or("predecessor is missing the species symbol")?;
    let expected_keys = [
        Key::String("length"),
        Key::String("name"),
        Key::String("prototype"),
        Key::String("all"),
        Key::String("allSettled"),
        Key::String("any"),
        Key::String("reject"),
        Key::String("resolve"),
        Key::Symbol(species),
    ];
    verify(
        v14::object(promise)
            .own
            .iter()
            .map(|entry| entry.key)
            .eq(expected_keys),
    )?;

    for (name, key) in METHODS {
        let method = registered(name)?;
        let entry = frozen(key, Value::Object(method));
        verify(v14::own_string(promise, &utf16(key)) == Some(&entry))?;
        verify(lookup_string(promise, &utf16(key)) == Some(&entry))?;
        let function = v14::object(method);
        verify(function.prototype == Some(function_proto))?;
        verify(function.call == Dispatch::Native)?;
        verify(function.construct == Dispatch::Absent)?;
        verify(!function.extensible && v14::scalar_slot(method).is_none())?;
        let expected = [
            frozen("length", Value::NumberBits(0x3ff0_0000_0000_0000)),
            frozen("name", Value::String(key)),
        ];
        verify(function.own == expected)?;
        for (descriptor, own_key) in expected.iter().zip(["length", "name"]) {
            verify(v14::own_string(method, &utf16(own_key)) == Some(descriptor))?;
        }
        verify(
            v14::symbols()
                .iter()
                .all(|&symbol| v14::own_symbol(method, symbol).is_none()),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-V14-SHAPE-1
#[test]
fn all_predecessor_descriptors_and_roles_lift() -> Result<(), &'static str> {
    for &previous in v13::objects() {
        let old = v13::object(previous);
        let id = Id::from_v13(previous);
        let new = v14::object(id);
        verify(new.prototype == old.prototype.map(Id::from_v13))?;
        verify(new.call == old.call && new.construct == old.construct)?;
        verify(new.extensible == old.extensible)?;
        verify(v14::scalar_slot(id) == v13::scalar_slot(previous))?;

        let mut expected: Vec<_> = old.own.iter().map(lift_property).collect();
        if previous.name() == "Promise" {
            expected.splice(
                4..4,
                [
                    frozen(
                        "allSettled",
                        Value::Object(registered("Promise.allSettled")?),
                    ),
                    frozen("any", Value::Object(registered("Promise.any")?)),
                ],
            );
        }
        verify(new.own == expected)?;

        for property in &expected {
            if let Key::String(key) = property.key {
                verify(v14::own_string(id, &utf16(key)) == Some(property))?;
            }
        }
        for &symbol in v13::symbols() {
            let property = v13::own_symbol(previous, symbol).map(lift_property);
            verify(v14::own_symbol(id, symbol) == property.as_ref())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V14-SHAPE-1
#[test]
fn global_recipes_protection_and_symbol_identities_lift() -> Result<(), &'static str> {
    verify(v14::symbols() == v13::symbols())?;
    for &symbol in v13::symbols() {
        verify(v14::symbol(symbol.name()) == Some(symbol))?;
        let altered = format!("{}\0", symbol.name());
        verify(v14::symbol(&altered) == v13::symbol(&altered))?;
    }

    let expected: Vec<_> = v13::initial_globals()
        .iter()
        .map(|global| v14::Global {
            name: global.name,
            writable: global.writable,
            enumerable: global.enumerable,
            configurable: global.configurable,
            value: match global.value {
                v13::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
                v13::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
                v13::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
            },
        })
        .collect();
    verify(v14::initial_globals() == expected)?;

    for name in expected
        .iter()
        .map(|global| global.name)
        .chain(v14::objects().iter().map(|id| id.name()))
        .chain([
            "",
            "allSettled",
            "any",
            "Infinity",
            "NaN",
            "undefined",
            "eval",
        ])
    {
        let mut units = utf16(name);
        verify(v14::is_protected(&units) == v13::is_protected(&units))?;
        units.push(0);
        verify(v14::is_protected(&units) == v13::is_protected(&units))?;
        units.pop();
        units.insert(0, 0xfeff);
        verify(v14::is_protected(&units) == v13::is_protected(&units))?;
    }
    Ok(())
}

// check: INTRINSIC-V14-ID-1, INTRINSIC-V14-SHAPE-1
#[test]
fn generated_lookup_probes_match_exact_key_model() -> Result<(), &'static str> {
    let mut seed = 0x58d2_7b14_u32;
    for &id in v14::objects() {
        for entry in v14::object(id).own {
            let Key::String(key) = entry.key else {
                continue;
            };
            let mut key_units = utf16(key);
            verify(v14::own_string(id, &key_units) == Some(entry))?;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let pos = seed as usize % (key_units.len() + 1);
            key_units.insert(pos, (seed >> 16) as u16);
            let expected = v14::object(id).own.iter().find(|property| {
                matches!(property.key, Key::String(s) if s.encode_utf16().eq(key_units.iter().copied()))
            });
            verify(v14::own_string(id, &key_units) == expected)?;
        }
        let mut near_name = id.name().to_owned();
        let position = near_name
            .char_indices()
            .nth(seed as usize % near_name.chars().count())
            .map(|(index, _)| index)
            .ok_or("cannot select a canonical name character")?;
        near_name.insert(position, '\u{200d}');
        verify(v14::intrinsic(&near_name).is_none())?;
    }
    Ok(())
}
