#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v17 as v17;
use pigiron_intrinsic_manifest_v18 as v18;
use v18::{Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value};

const FUNCTIONS: &[(&str, f64, &str)] = &[
    ("RegExp", 2.0, "RegExp"),
    ("RegExp.get [@@species]", 0.0, "get [Symbol.species]"),
    ("RegExp.prototype.exec", 1.0, "exec"),
    ("RegExp.prototype.get dotAll", 0.0, "get dotAll"),
    ("RegExp.prototype.get flags", 0.0, "get flags"),
    ("RegExp.prototype.get global", 0.0, "get global"),
    ("RegExp.prototype.get hasIndices", 0.0, "get hasIndices"),
    ("RegExp.prototype.get ignoreCase", 0.0, "get ignoreCase"),
    ("RegExp.prototype.get multiline", 0.0, "get multiline"),
    ("RegExp.prototype.get source", 0.0, "get source"),
    ("RegExp.prototype.get sticky", 0.0, "get sticky"),
    ("RegExp.prototype.get unicode", 0.0, "get unicode"),
    ("RegExp.prototype.get unicodeSets", 0.0, "get unicodeSets"),
    ("RegExp.prototype.test", 1.0, "test"),
    ("RegExp.prototype.toString", 0.0, "toString"),
];

const PROTOTYPE_EDGES: &[(&str, &str, bool)] = &[
    ("constructor", "RegExp", false),
    ("exec", "RegExp.prototype.exec", false),
    ("dotAll", "RegExp.prototype.get dotAll", true),
    ("flags", "RegExp.prototype.get flags", true),
    ("global", "RegExp.prototype.get global", true),
    ("hasIndices", "RegExp.prototype.get hasIndices", true),
    ("ignoreCase", "RegExp.prototype.get ignoreCase", true),
    ("multiline", "RegExp.prototype.get multiline", true),
    ("source", "RegExp.prototype.get source", true),
    ("sticky", "RegExp.prototype.get sticky", true),
    ("test", "RegExp.prototype.test", false),
    ("toString", "RegExp.prototype.toString", false),
    ("unicode", "RegExp.prototype.get unicode", true),
    ("unicodeSets", "RegExp.prototype.get unicodeSets", true),
];

fn require(verdict: bool) -> Result<(), &'static str> {
    if verdict {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn intrinsic(name: &str) -> Result<Id, &'static str> {
    v18::intrinsic(name).ok_or("specgraph assertion")
}

fn u16s(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn data(key: Key, value: Value) -> OwnProperty {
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

fn getter(key: Key, id: Id) -> OwnProperty {
    OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Accessor {
            get: Some(id),
            set: None,
        },
    }
}

fn lookup(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(text) => v18::own_string(id, &u16s(text)),
        Key::Symbol(symbol) => v18::own_symbol(id, symbol),
    }
}

fn compare_own(id: Id, expected: &[OwnProperty]) -> Result<(), &'static str> {
    require(v18::object(id).own == expected)?;
    for descriptor in expected {
        require(lookup(id, descriptor.key) == Some(descriptor))?;
    }
    Ok(())
}

fn lift_value(value: v17::Value) -> Value {
    match value {
        v17::Value::Undefined => Value::Undefined,
        v17::Value::NumberBits(bits) => Value::NumberBits(bits),
        v17::Value::String(text) => Value::String(text),
        v17::Value::Object(id) => Value::Object(Id::from_v17(id)),
        v17::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_descriptor(own: &v17::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v17::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v17::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v17),
            set: set.map(Id::from_v17),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

// check: INTRINSIC-V18-ID-1
#[test]
fn exact_enumeration_and_revision_bridge() -> Result<(), &'static str> {
    require(v18::PROFILE == "locked-realm-bootstrap-v18")?;
    let additions = FUNCTIONS
        .iter()
        .map(|&(id, _, _)| id)
        .chain(["RegExp.prototype"])
        .collect::<Vec<_>>();
    let mut expected: Vec<_> = v17::objects().iter().map(|&id| id.name()).collect();
    expected.extend(additions.iter().copied());
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let actual: Vec<_> = v18::objects().iter().map(|&id| id.name()).collect();
    require(actual == expected)?;
    require(actual.windows(2).all(|pair| pair[0] < pair[1]))?;
    for &id in v17::objects() {
        let lifted = Id::from_v17(id);
        require(v18::intrinsic(id.name()) == Some(lifted) && lifted.as_v17() == Some(id))?;
    }
    require(
        v18::objects()
            .iter()
            .filter(|id| id.as_v17().is_none())
            .count()
            == 16,
    )?;
    for name in additions {
        let id = intrinsic(name)?;
        require(id.name() == name && id.as_v17().is_none() && v17::intrinsic(name).is_none())?;
        for miss in [
            name.to_ascii_lowercase(),
            name.to_ascii_uppercase(),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            format!(" {name}"),
            format!("{name} "),
        ] {
            require(v18::intrinsic(&miss).is_none())?;
        }
    }
    for alias in [
        "RegExp.get [Symbol.species]",
        "get [Symbol.species]",
        "RegExp[@@species]",
        "RegExp.prototype.flags",
        "%RegExp%",
        "%RegExp.prototype%",
        "RegExp.escape",
        "RegExp.prototype.compile",
        "RegExp String Iterator",
        "RegExpStringIterator.prototype",
        "RegExp.prototype[@@match]",
        "RegExp.prototype[@@matchAll]",
        "RegExp.prototype[@@replace]",
        "RegExp.prototype[@@search]",
        "RegExp.prototype[@@split]",
        "RegExp.prototype[@@toStringTag]",
        "String.prototype.match",
        "String.prototype.matchAll",
        "String.prototype.replace",
        "String.prototype.replaceAll",
        "String.prototype.search",
        "String.prototype.split",
    ] {
        require(v18::intrinsic(alias).is_none())?;
    }
    for &(key, target, is_getter) in PROTOTYPE_EDGES {
        if is_getter {
            require(v18::intrinsic(&format!("RegExp.prototype.{key}")).is_none())?;
            require(v18::intrinsic(&format!("get {key}")).is_none())?;
            require(v18::intrinsic(target).is_some())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V18-SHAPE-1
#[test]
fn ordered_locked_regexp_shapes() -> Result<(), &'static str> {
    let function_prototype = intrinsic("Function.prototype")?;
    let object_prototype = intrinsic("Object.prototype")?;
    let constructor = intrinsic("RegExp")?;
    let prototype = intrinsic("RegExp.prototype")?;
    let species = v17::symbol("species").ok_or("predecessor species symbol missing")?;
    for &(canonical, length, name) in FUNCTIONS {
        let id = intrinsic(canonical)?;
        let object = v18::object(id);
        require(object.prototype == Some(function_prototype))?;
        require(object.call == Dispatch::Native)?;
        let construct = if id == constructor {
            Dispatch::Native
        } else {
            Dispatch::Absent
        };
        require(object.construct == construct && !object.extensible)?;
        require(v18::scalar_slot(id).is_none())?;
        let mut expected = vec![
            data(Key::String("length"), Value::NumberBits(length.to_bits())),
            data(Key::String("name"), Value::String(name)),
        ];
        if id == constructor {
            expected.push(data(Key::String("prototype"), Value::Object(prototype)));
            expected.push(getter(
                Key::Symbol(species),
                intrinsic("RegExp.get [@@species]")?,
            ));
        }
        compare_own(id, &expected)?;
    }

    let object = v18::object(prototype);
    require(object.prototype == Some(object_prototype))?;
    require(object.call == Dispatch::Absent && object.construct == Dispatch::Absent)?;
    require(!object.extensible && v18::scalar_slot(prototype).is_none())?;
    let mut expected = Vec::new();
    for &(key, target, is_getter) in PROTOTYPE_EDGES {
        let id = intrinsic(target)?;
        let key = Key::String(key);
        expected.push(if is_getter {
            getter(key, id)
        } else {
            data(key, Value::Object(id))
        });
    }
    compare_own(prototype, &expected)?;
    require(lookup(prototype, Key::String("valueOf")).is_none())?;
    require(
        lookup(object_prototype, Key::String("valueOf"))
            == Some(&data(
                Key::String("valueOf"),
                Value::Object(intrinsic("Object.prototype.valueOf")?),
            )),
    )?;
    require(lookup(prototype, Key::String("lastIndex")).is_none())?;
    require(
        lookup(function_prototype, Key::String("constructor"))
            == Some(&data(
                Key::String("constructor"),
                Value::Object(intrinsic("InertFunction")?),
            )),
    )
}

// check: INTRINSIC-V18-SHAPE-1
#[test]
fn exact_own_keys_and_symbol_lookup() -> Result<(), &'static str> {
    let prototype = intrinsic("RegExp.prototype")?;
    let constructor = intrinsic("RegExp")?;
    require(
        v18::own_string(prototype, &u16s("unicodeSets"))
            == Some(&getter(
                Key::String("unicodeSets"),
                intrinsic("RegExp.prototype.get unicodeSets")?,
            )),
    )?;
    for miss in [
        "UnicodeSets",
        "unicodeSets\0",
        "\u{feff}unicodeSets",
        " unicodeSets",
    ] {
        require(v18::own_string(prototype, &u16s(miss)).is_none())?;
    }
    let lone_surrogate: Vec<_> = [0xd800].into_iter().chain(u16s("unicodeSets")).collect();
    require(v18::own_string(prototype, &lone_surrogate).is_none())?;
    for miss in [
        "species",
        "@@species",
        "[@@species]",
        "Symbol.species",
        "get [Symbol.species]",
        "escape",
    ] {
        require(lookup(constructor, Key::String(miss)).is_none())?;
        require(lookup(prototype, Key::String(miss)).is_none())?;
    }
    for &symbol in v17::symbols() {
        require(v18::own_symbol(prototype, symbol).is_none())?;
        require(v18::own_symbol(constructor, symbol).is_some() == (symbol.name() == "species"))?;
    }
    require(lookup(prototype, Key::String("compile")).is_none())?;
    let string_prototype = intrinsic("String.prototype")?;
    for miss in [
        "match",
        "matchAll",
        "replace",
        "replaceAll",
        "search",
        "split",
    ] {
        require(lookup(string_prototype, Key::String(miss)).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V18-SHAPE-1
#[test]
fn every_predecessor_shape_and_edge_lifts() -> Result<(), &'static str> {
    for &old_id in v17::objects() {
        let old = v17::object(old_id);
        let id = Id::from_v17(old_id);
        let new = v18::object(id);
        require(new.prototype == old.prototype.map(Id::from_v17))?;
        require(new.call == old.call && new.construct == old.construct)?;
        require(new.extensible == old.extensible)?;
        require(v18::scalar_slot(id) == v17::scalar_slot(old_id))?;
        let expected: Vec<_> = old.own.iter().map(lift_descriptor).collect();
        compare_own(id, &expected)?;
        for &symbol in v17::symbols() {
            let expected = v17::own_symbol(old_id, symbol).map(lift_descriptor);
            require(v18::own_symbol(id, symbol) == expected.as_ref())?;
        }
    }
    Ok(())
}

fn lift_global(recipe: &v17::Global) -> Global {
    let value = match recipe.value {
        v17::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v17::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v17::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: recipe.name,
        value,
        writable: recipe.writable,
        enumerable: recipe.enumerable,
        configurable: recipe.configurable,
    }
}

// check: INTRINSIC-V18-GLOBALS-1
#[test]
fn exact_recipe_protection_and_symbol_delta() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v17::initial_globals().iter().map(lift_global).collect();
    require(expected.last().map(|recipe| recipe.name) == Some("lockdown"))?;
    let protected_names = expected
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function"]);
    for name in protected_names {
        let exact = u16s(name);
        require(v17::is_protected(&exact) && v18::is_protected(&exact))?;
        for text in [
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            name.to_ascii_lowercase(),
        ] {
            let candidate = u16s(&text);
            require(v18::is_protected(&candidate) == v17::is_protected(&candidate))?;
        }
    }
    expected.push(Global {
        name: "RegExp",
        value: GlobalValue::Static(Value::Object(intrinsic("RegExp")?)),
        writable: false,
        enumerable: false,
        configurable: false,
    });
    require(v18::initial_globals() == expected)?;
    let regexp = [0x0052, 0x0065, 0x0067, 0x0045, 0x0078, 0x0070];
    require(!v17::is_protected(&regexp) && v18::is_protected(&regexp))?;
    for miss in [
        "regexp",
        "REGEXP",
        "RegExp\0",
        "\u{feff}RegExp",
        " RegExp",
        "userEndowment",
    ] {
        require(!v18::is_protected(&u16s(miss)))?;
    }
    let lone_surrogate: Vec<_> = regexp.into_iter().chain([0xd800]).collect();
    require(!v18::is_protected(&lone_surrogate))?;
    require(v18::symbols() == v17::symbols())?;
    for &symbol in v17::symbols() {
        require(v18::symbol(symbol.name()) == Some(symbol))?;
    }
    for miss in ["Species", "species\0", "Symbol.species", "@@species"] {
        require(v18::symbol(miss).is_none())?;
    }
    Ok(())
}

fn verify_member(id: Id) -> Result<(), &'static str> {
    require(v18::objects().contains(&id) && v18::intrinsic(id.name()) == Some(id))
}

fn reflected_id(owner: Id, key: Key, is_getter: bool) -> Result<Id, &'static str> {
    match lookup(owner, key).map(|descriptor| descriptor.property) {
        Some(Property::Data {
            value: Value::Object(id),
            ..
        }) if !is_getter => Ok(id),
        Some(Property::Accessor {
            get: Some(id),
            set: None,
        }) if is_getter => Ok(id),
        _ => Err("specgraph assertion"),
    }
}

// check: INTRINSIC-V18-REALM-1
#[test]
fn graph_closure_and_repeated_alias_resolution() -> Result<(), &'static str> {
    for &id in v18::objects() {
        let mut next = v18::object(id).prototype;
        let mut depth = 0;
        while let Some(prototype) = next {
            verify_member(prototype)?;
            depth += 1;
            require(depth < v18::objects().len())?;
            next = v18::object(prototype).prototype;
        }

        for descriptor in v18::object(id).own {
            match descriptor.property {
                Property::Data {
                    value: Value::Object(target),
                    ..
                } => verify_member(target)?,
                Property::Accessor { get, set } => {
                    for target in [get, set].into_iter().flatten() {
                        verify_member(target)?;
                    }
                }
                Property::Data { .. } => {}
            }
        }
    }
    for recipe in v18::initial_globals() {
        if let GlobalValue::Static(Value::Object(target)) = recipe.value {
            verify_member(target)?;
        }
    }

    let constructor = intrinsic("RegExp")?;
    let prototype = intrinsic("RegExp.prototype")?;
    let species = v17::symbol("species").ok_or("predecessor species symbol missing")?;
    for _ in 0..2 {
        let forward = reflected_id(constructor, Key::String("prototype"), false)?;
        let backward = reflected_id(forward, Key::String("constructor"), false)?;
        require(forward == prototype && backward == constructor)?;
        require(reflected_id(backward, Key::String("prototype"), false)? == forward)?;
        require(
            reflected_id(backward, Key::Symbol(species), true)?
                == intrinsic("RegExp.get [@@species]")?,
        )?;
        for &(key, target, is_getter) in PROTOTYPE_EDGES {
            require(reflected_id(forward, Key::String(key), is_getter)? == intrinsic(target)?)?;
        }
    }
    Ok(())
}
