#![forbid(unsafe_code)]

use new::{Dispatch, Id, Key, OwnProperty, Property, Value};
use pigiron_intrinsic_manifest_v15 as old;
use pigiron_intrinsic_manifest_v16 as new;

const REFLECT_METHODS: [(&str, &str, f64); 2] = [
    ("Reflect.apply", "apply", 3.0),
    ("Reflect.construct", "construct", 2.0),
];

fn verify(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn lift_value(value: old::Value) -> Value {
    match value {
        old::Value::Undefined => Value::Undefined,
        old::Value::NumberBits(bits) => Value::NumberBits(bits),
        old::Value::String(text) => Value::String(text),
        old::Value::Object(id) => Value::Object(Id::from_v15(id)),
        old::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(entry: &old::OwnProperty) -> OwnProperty {
    OwnProperty {
        key: entry.key,
        enumerable: entry.enumerable,
        configurable: entry.configurable,
        property: match entry.property {
            old::Property::Data { value, writable } => Property::Data {
                value: lift_value(value),
                writable,
            },
            old::Property::Accessor { get, set } => Property::Accessor {
                get: get.map(Id::from_v15),
                set: set.map(Id::from_v15),
            },
        },
    }
}

fn locked_data(key: &'static str, value: Value) -> OwnProperty {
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

// check: INTRINSIC-V16-ID-1
#[test]
fn canonical_enumeration_is_the_exact_byte_sorted_merge() -> Result<(), &'static str> {
    let mut expected: Vec<_> = old::objects().iter().map(|id| id.name()).collect();
    expected.extend(REFLECT_METHODS.iter().map(|&(name, _, _)| name));
    expected.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));

    verify(new::PROFILE == "locked-realm-bootstrap-v16")?;
    verify(new::objects().iter().map(|id| id.name()).eq(expected))?;
    for &id in old::objects() {
        let lifted = Id::from_v15(id);
        verify(lifted.name() == id.name())?;
        verify(lifted.as_v15() == Some(id))?;
    }
    for &id in new::objects() {
        verify(new::intrinsic(id.name()) == Some(id))?;
        verify(id.as_v15() == old::intrinsic(id.name()))?;
        if let Some(previous) = id.as_v15() {
            verify(Id::from_v15(previous) == id)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-ID-1
#[test]
fn native_lookup_rejects_near_names_and_byte_variations() -> Result<(), &'static str> {
    for (name, _, _) in REFLECT_METHODS {
        let exact = new::intrinsic(name);
        verify(exact.is_some_and(|id| id.name() == name && id.as_v15().is_none()))?;
        for variant in [
            name.to_ascii_uppercase(),
            name.to_ascii_lowercase(),
            format!("{name}\0"),
            format!("{name} "),
            format!(" {name}"),
            format!("\u{feff}{name}"),
            format!("{name}\u{1f600}"),
            format!("{name}.prototype"),
            name.replace('.', "\u{ff0e}"),
            name.replace('.', "\0."),
        ] {
            verify(new::intrinsic(&variant).is_none())?;
        }
        verify(new::intrinsic(&name[..name.len() - 1]).is_none())?;
    }
    for name in [
        "Apply",
        "apply",
        "construct",
        "Reflect.Apply",
        "Reflect.Construct",
        "Reflect.ownkeys",
        "Reflect.apply.call",
    ] {
        verify(new::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn predecessor_objects_and_edges_lift_in_full() -> Result<(), &'static str> {
    for &id in old::objects() {
        let previous = old::object(id);
        let lifted = Id::from_v15(id);
        let current = new::object(lifted);
        verify(current.prototype == previous.prototype.map(Id::from_v15))?;
        verify(current.call == previous.call && current.construct == previous.construct)?;
        verify(current.extensible == previous.extensible)?;
        verify(new::scalar_slot(lifted) == old::scalar_slot(id))?;
        let entries = previous.own.iter().map(lift_property);
        if id.name() == "Reflect" {
            verify(
                current
                    .own
                    .get(2..)
                    .is_some_and(|tail| tail.iter().copied().eq(entries)),
            )?;
        } else {
            verify(current.own.iter().copied().eq(entries))?;
        }

        for entry in previous.own.iter().map(lift_property) {
            let actual = match entry.key {
                Key::String(key) => new::own_string(lifted, &utf16(key)),
                Key::Symbol(key) => new::own_symbol(lifted, key),
            };
            verify(actual == Some(&entry))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn symbols_globals_and_protected_names_are_inherited() -> Result<(), &'static str> {
    verify(new::symbols() == old::symbols())?;
    for &symbol in old::symbols() {
        verify(new::symbol(symbol.name()) == Some(symbol))?;
        verify(new::symbol(&format!("{}\0", symbol.name())).is_none())?;
    }
    let expected = old::initial_globals().iter().map(|recipe| new::Global {
        name: recipe.name,
        value: match recipe.value {
            old::GlobalValue::Static(value) => new::GlobalValue::Static(lift_value(value)),
            old::GlobalValue::CompartmentGlobal => new::GlobalValue::CompartmentGlobal,
            old::GlobalValue::CompartmentConstructor => new::GlobalValue::CompartmentConstructor,
        },
        writable: recipe.writable,
        enumerable: recipe.enumerable,
        configurable: recipe.configurable,
    });
    verify(new::initial_globals().iter().copied().eq(expected))?;

    let names = old::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(old::objects().iter().map(|id| id.name()))
        .chain(
            REFLECT_METHODS
                .into_iter()
                .flat_map(|(id, name, _)| [id, name]),
        )
        .chain(["", "eval", "Function", "constructor", "__proto__"]);
    for name in names {
        for spelling in [
            name.to_owned(),
            name.to_ascii_lowercase(),
            format!("{name}\0"),
        ] {
            let spelling = utf16(&spelling);
            verify(new::is_protected(&spelling) == old::is_protected(&spelling))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn reflect_has_two_locked_edges_to_distinct_nonconstructors() -> Result<(), &'static str> {
    let reflect = new::intrinsic("Reflect");
    let function_prototype = new::intrinsic("Function.prototype");
    let own_keys = new::intrinsic("Reflect.ownKeys");
    let tag = new::symbol("toStringTag");
    verify(
        reflect.is_some() && function_prototype.is_some() && own_keys.is_some() && tag.is_some(),
    )?;
    let (Some(reflect), Some(own_keys), Some(tag)) = (reflect, own_keys, tag) else {
        return Err("specgraph assertion");
    };

    verify(new::object(reflect).own.iter().map(|entry| entry.key).eq([
        Key::String("apply"),
        Key::String("construct"),
        Key::String("ownKeys"),
        Key::Symbol(tag),
    ]))?;

    let mut distinct = vec![reflect, own_keys];
    for (index, (canonical, name, length)) in REFLECT_METHODS.into_iter().enumerate() {
        let Some(id) = new::intrinsic(canonical) else {
            return Err("specgraph assertion");
        };
        verify(!distinct.contains(&id))?;
        distinct.push(id);

        let edge = locked_data(name, Value::Object(id));
        verify(new::object(reflect).own.get(index) == Some(&edge))?;
        verify(new::own_string(reflect, &utf16(name)) == Some(&edge))?;

        let callable = new::object(id);
        verify(callable.prototype == function_prototype)?;
        verify(callable.call == Dispatch::Native && callable.construct == Dispatch::Absent)?;
        verify(!callable.extensible && new::scalar_slot(id).is_none())?;
        let expected = [
            locked_data("length", Value::NumberBits(length.to_bits())),
            locked_data("name", Value::String(name)),
        ];
        verify(callable.own == expected)?;
        for &(key, entry) in &[("length", expected[0]), ("name", expected[1])] {
            verify(new::own_string(id, &utf16(key)) == Some(&entry))?;
        }
        for key in [
            "prototype",
            "constructor",
            "apply",
            "construct",
            "ownKeys",
            "Symbol.toStringTag",
        ] {
            verify(new::own_string(id, &utf16(key)).is_none())?;
        }
        for &symbol in old::symbols() {
            verify(new::own_symbol(id, symbol).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn reflect_lookup_compares_utf16_units_and_symbol_identity() -> Result<(), &'static str> {
    let Some(reflect) = new::intrinsic("Reflect") else {
        return Err("specgraph assertion");
    };
    for (name, _, _) in REFLECT_METHODS {
        let Some(id) = new::intrinsic(name) else {
            return Err("specgraph assertion");
        };
        for (owner, keys) in [
            (reflect, &["apply", "construct", "ownKeys"][..]),
            (id, &["length", "name"][..]),
        ] {
            for key in keys {
                let exact = utf16(key);
                for near in [
                    utf16(&key.to_ascii_uppercase()),
                    utf16(&format!("{key} ")),
                    utf16(&format!("\0{key}")),
                    utf16(&format!("{key}\0")),
                    utf16(&format!("\u{feff}{key}")),
                    utf16(&format!("{key}\u{1f600}")),
                    exact[..exact.len() - 1].to_vec(),
                ] {
                    verify(new::own_string(owner, &near).is_none())?;
                }
                for replacement in [0, 0xd800, 0xdfff, 0xfffd, 0xffff, exact[0] | 0x100] {
                    let mut near = exact.clone();
                    near[0] = replacement;
                    verify(new::own_string(owner, &near).is_none())?;
                }
                for suffix in [0xd800, 0xdc00] {
                    let mut near = exact.clone();
                    near.push(suffix);
                    verify(new::own_string(owner, &near).is_none())?;
                }
            }
        }
    }
    for spelling in ["Symbol.toStringTag", "@@toStringTag", "toStringTag"] {
        verify(new::own_string(reflect, &utf16(spelling)).is_none())?;
    }
    for &id in old::symbols() {
        let previous = old::intrinsic("Reflect").and_then(|owner| old::own_symbol(owner, id));
        verify(new::own_symbol(reflect, id).copied() == previous.map(lift_property))?;
    }
    Ok(())
}
