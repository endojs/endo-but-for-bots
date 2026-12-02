#![forbid(unsafe_code)]

use manifest::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, SymbolId, Value};
use pigiron_intrinsic_manifest_v14 as previous;
use pigiron_intrinsic_manifest_v15 as manifest;

const ASSERTION: &str = "specgraph assertion";
const TYPED_ARRAY: &str = "TypedArray.prototype";
const UINT8_ARRAY: &str = "Uint8Array.prototype";
const METHODS: [(&str, &str); 3] = [
    ("entries", "TypedArray.prototype.entries"),
    ("keys", "TypedArray.prototype.keys"),
    ("values", "TypedArray.prototype.values"),
];

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(ASSERTION)
}

fn id(name: &str) -> Result<Id, &'static str> {
    manifest::intrinsic(name).ok_or(ASSERTION)
}

fn symbol(name: &str) -> Result<SymbolId, &'static str> {
    manifest::symbol(name).ok_or(ASSERTION)
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn own(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(name) => manifest::own_string(id, &utf16(name)),
        Key::Symbol(symbol) => manifest::own_symbol(id, symbol),
    }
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

fn value_from_previous(value: previous::Value) -> Value {
    match value {
        previous::Value::Undefined => Value::Undefined,
        previous::Value::NumberBits(bits) => Value::NumberBits(bits),
        previous::Value::String(text) => Value::String(text),
        previous::Value::Object(id) => Value::Object(Id::from_v14(id)),
        previous::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn property_from_previous(descriptor: &previous::OwnProperty) -> OwnProperty {
    let property = match descriptor.property {
        previous::Property::Data { value, writable } => Property::Data {
            value: value_from_previous(value),
            writable,
        },
        previous::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v14),
            set: set.map(Id::from_v14),
        },
    };
    OwnProperty {
        key: descriptor.key,
        enumerable: descriptor.enumerable,
        configurable: descriptor.configurable,
        property,
    }
}

fn visible_own_chain(mut receiver: Id, key: Key) -> Option<&'static OwnProperty> {
    // The finite catalog bounds each acyclic chain without hanging on bad metadata.
    for _ in manifest::objects() {
        if let Some(descriptor) = own(receiver, key) {
            return Some(descriptor);
        }
        receiver = manifest::object(receiver).prototype?;
    }
    None
}

// check: INTRINSIC-V15-ID-1
#[test]
fn canonical_catalog_and_predecessor_bridge() -> Result<(), &'static str> {
    require(manifest::PROFILE == "locked-realm-bootstrap-v15")?;
    let mut expected_names: Vec<_> = previous::objects().iter().map(|id| id.name()).collect();
    expected_names.extend(METHODS.map(|(_, name)| name));
    expected_names.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));
    let observed_names: Vec<_> = manifest::objects().iter().map(|id| id.name()).collect();
    require(observed_names == expected_names)?;

    for (&row, name) in manifest::objects().iter().zip(expected_names) {
        require(id(name)? == row)?;
        require(row.as_v14() == previous::intrinsic(name))?;
        if let Some(original) = row.as_v14() {
            require(Id::from_v14(original) == row)?;
        }
        for malformed in [
            name.to_ascii_uppercase(),
            name.to_ascii_lowercase(),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
        ] {
            if malformed != name {
                require(manifest::intrinsic(&malformed).is_none())?;
            }
        }
    }

    for &original in previous::objects() {
        let lifted = Id::from_v14(original);
        require(lifted.as_v14() == Some(original))?;
        require(lifted == id(original.name())?)?;
    }

    for spelling in [
        "TypedArray.prototype[@@iterator]",
        "TypedArray.prototype[Symbol.iterator]",
        "TypedArray.prototype.Symbol.iterator",
        "TypedArray.prototype.iterator",
        "Symbol.iterator",
        "",
    ] {
        require(manifest::intrinsic(spelling).is_none())?;
    }
    for (_, name) in METHODS {
        require(id(name)?.as_v14().is_none())?;
        require(previous::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn predecessor_objects_preserve_metadata_and_order() -> Result<(), &'static str> {
    for &original in previous::objects() {
        let lifted = Id::from_v14(original);
        let before = previous::object(original);
        let after = manifest::object(lifted);
        require(after.prototype == before.prototype.map(Id::from_v14))?;
        require(after.extensible == before.extensible)?;
        require(after.call == before.call && after.construct == before.construct)?;
        require(manifest::scalar_slot(lifted) == previous::scalar_slot(original))?;

        let expected: Vec<_> = before.own.iter().map(property_from_previous).collect();
        if original.name() == TYPED_ARRAY {
            let iterator = symbol("iterator")?;
            let inherited: Vec<_> = after
                .own
                .iter()
                .copied()
                .filter(|descriptor| {
                    !matches!(descriptor.key, Key::String("entries" | "keys" | "values"))
                        && descriptor.key != Key::Symbol(iterator)
                })
                .collect();
            require(inherited == expected)?;
        } else {
            require(after.own == expected)?;
        }
        for descriptor in &expected {
            require(own(lifted, descriptor.key) == Some(descriptor))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn typed_array_own_order_and_receiver_visibility() -> Result<(), &'static str> {
    let typed = id(TYPED_ARRAY)?;
    let concrete = id(UINT8_ARRAY)?;
    let array = id("Array.prototype")?;
    let iterator = symbol("iterator")?;
    let tag = symbol("toStringTag")?;
    let expected_keys = [
        Key::String("constructor"),
        Key::String("buffer"),
        Key::String("byteLength"),
        Key::String("byteOffset"),
        Key::String("entries"),
        Key::String("keys"),
        Key::String("length"),
        Key::String("subarray"),
        Key::String("values"),
        Key::Symbol(iterator),
        Key::Symbol(tag),
    ];
    require(
        manifest::object(typed)
            .own
            .iter()
            .map(|row| row.key)
            .eq(expected_keys),
    )?;
    require(manifest::object(concrete).prototype == Some(typed))?;
    require(
        manifest::object(concrete)
            .own
            .iter()
            .map(|row| row.key)
            .eq([Key::String("constructor"), Key::String("BYTES_PER_ELEMENT")]),
    )?;

    let mut typed_methods = Vec::new();
    for (name, canonical) in METHODS {
        let expected = id(canonical)?;
        let array_method = id(&format!("Array.prototype.{name}"))?;
        let key = Key::String(name);
        let descriptor = data(key, Value::Object(expected));
        require(own(typed, key) == Some(&descriptor))?;
        require(own(concrete, key).is_none())?;
        require(visible_own_chain(concrete, key) == Some(&descriptor))?;
        require(own(array, key) == Some(&data(key, Value::Object(array_method))))?;
        require(!typed_methods.contains(&expected))?;
        typed_methods.push(expected);
    }
    for typed_method in typed_methods {
        for (name, _) in METHODS {
            require(typed_method != id(&format!("Array.prototype.{name}"))?)?;
        }
    }

    let key = Key::Symbol(iterator);
    let values = id("TypedArray.prototype.values")?;
    let alias = data(key, Value::Object(values));
    require(own(typed, key) == Some(&alias))?;
    require(own(concrete, key).is_none())?;
    require(visible_own_chain(concrete, key) == Some(&alias))?;
    require(own(array, key) == Some(&data(key, Value::Object(id("Array.prototype.values")?))))?;
    for name in [
        "iterator",
        "@@iterator",
        "Symbol.iterator",
        "[Symbol.iterator]",
    ] {
        require(own(typed, Key::String(name)).is_none())?;
        require(own(concrete, Key::String(name)).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn new_functions_have_frozen_native_metadata() -> Result<(), &'static str> {
    let function_proto = id("Function.prototype")?;
    for (name, canonical) in METHODS {
        let function = id(canonical)?;
        let shape = manifest::object(function);
        let descriptors = [
            data(Key::String("length"), Value::NumberBits(0)),
            data(Key::String("name"), Value::String(name)),
        ];
        require(shape.prototype == Some(function_proto))?;
        require(shape.call == Dispatch::Native)?;
        require(shape.construct == Dispatch::Absent)?;
        require(!shape.extensible)?;
        require(shape.own == descriptors)?;
        require(manifest::scalar_slot(function).is_none())?;
        require(own(function, Key::String("prototype")).is_none())?;
        for descriptor in &descriptors {
            require(own(function, descriptor.key) == Some(descriptor))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn global_recipes_protected_names_and_symbol_registry_are_unchanged() -> Result<(), &'static str> {
    let before = previous::initial_globals();
    let after = manifest::initial_globals();
    require(after.len() == before.len())?;
    for (observed, expected) in after.iter().zip(before) {
        let expected_value = match expected.value {
            previous::GlobalValue::Static(value) => GlobalValue::Static(value_from_previous(value)),
            previous::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            previous::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        require(observed.name == expected.name && observed.value == expected_value)?;
        require(observed.writable == expected.writable)?;
        require(observed.enumerable == expected.enumerable)?;
        require(observed.configurable == expected.configurable)?;

        for spelling in [
            expected.name.to_owned(),
            expected.name.to_ascii_uppercase(),
            expected.name.to_ascii_lowercase(),
            format!("{}\0", expected.name),
            format!("\u{feff}{}", expected.name),
        ] {
            let units = utf16(&spelling);
            require(manifest::is_protected(&units) == previous::is_protected(&units))?;
        }
    }
    for (key, canonical) in METHODS {
        for name in [key, canonical] {
            require(!manifest::is_protected(&utf16(name)))?;
        }
    }

    require(manifest::symbols() == previous::symbols())?;
    for &registered in previous::symbols() {
        let name = registered.name();
        require(symbol(name)? == registered)?;
        for spelling in [
            name.to_ascii_uppercase(),
            name.to_ascii_lowercase(),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
        ] {
            if spelling != name {
                require(manifest::symbol(&spelling).is_none())?;
            }
        }
    }
    Ok(())
}

fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn exact_utf16_and_symbol_own_lookup() -> Result<(), &'static str> {
    let mut seed = 0x93a6_73e1;
    let mut probe = Vec::new();
    for &owner in manifest::objects() {
        let ordered = manifest::object(owner).own;
        for descriptor in ordered {
            let Key::String(name) = descriptor.key else {
                continue;
            };
            let units = utf16(name);
            // Probe each insertion boundary, including unpaired surrogate code units.
            require(manifest::own_string(owner, &units) == Some(descriptor))?;
            for index in 0..=units.len() {
                for inserted in [0, 0xfeff, 0xd800, 0xdc00, next(&mut seed) as u16] {
                    probe.clear();
                    probe.extend_from_slice(&units);
                    probe.insert(index, inserted);
                    let expected = ordered.iter().find(|candidate| match candidate.key {
                        Key::String(key) => key.encode_utf16().eq(probe.iter().copied()),
                        Key::Symbol(_) => false,
                    });
                    require(manifest::own_string(owner, &probe) == expected)?;
                }
            }
        }
        for &registered in manifest::symbols() {
            let expected = ordered
                .iter()
                .find(|row| row.key == Key::Symbol(registered));
            require(manifest::own_symbol(owner, registered) == expected)?;
        }
    }
    Ok(())
}
