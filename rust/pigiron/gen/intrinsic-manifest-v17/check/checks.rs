#![forbid(unsafe_code)]

use new::{Dispatch, Id, Key, OwnProperty, Property, Value};
use pigiron_intrinsic_manifest_v16 as old;
use pigiron_intrinsic_manifest_v17 as new;

const ADDED: [&str; 8] = [
    "AsyncIterator.prototype",
    "AsyncIterator.prototype[@@asyncIterator]",
    "AsyncGenerator.prototype",
    "AsyncGenerator.prototype.next",
    "AsyncGenerator.prototype.return",
    "AsyncGenerator.prototype.throw",
    "AsyncGeneratorFunction.prototype",
    "InertAsyncGeneratorFunction",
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
        old::Value::Object(id) => Value::Object(Id::from_v16(id)),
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
                get: get.map(Id::from_v16),
                set: set.map(Id::from_v16),
            },
        },
    }
}

// check: INTRINSIC-V17-ID-1
#[test]
fn canonical_enumeration_is_the_exact_byte_sorted_merge() -> Result<(), &'static str> {
    let mut expected: Vec<_> = old::objects().iter().map(|id| id.name()).collect();
    expected.extend(ADDED);
    expected.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));

    verify(new::PROFILE == "locked-realm-bootstrap-v17")?;
    verify(new::objects().iter().map(|id| id.name()).eq(expected))?;
    for &id in old::objects() {
        let lifted = Id::from_v16(id);
        verify(lifted.name() == id.name())?;
        verify(lifted.as_v16() == Some(id))?;
    }
    for &id in new::objects() {
        verify(new::intrinsic(id.name()) == Some(id))?;
        verify(id.as_v16() == old::intrinsic(id.name()))?;
        if let Some(previous) = id.as_v16() {
            verify(Id::from_v16(previous) == id)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V17-SHAPE-1
#[test]
fn predecessor_objects_and_edges_lift_in_full() -> Result<(), &'static str> {
    for &id in old::objects() {
        let previous = old::object(id);
        let lifted = Id::from_v16(id);
        let current = new::object(lifted);
        verify(current.prototype == previous.prototype.map(Id::from_v16))?;
        verify(current.call == previous.call && current.construct == previous.construct)?;
        verify(current.extensible == previous.extensible)?;
        verify(new::scalar_slot(lifted) == old::scalar_slot(id))?;
        let entries = previous.own.iter().map(lift_property);
        verify(current.own.iter().copied().eq(entries))?;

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

// check: INTRINSIC-V17-SHAPE-1
#[test]
fn symbols_globals_and_protected_names_are_inherited() -> Result<(), &'static str> {
    verify(new::symbols() == old::symbols())?;
    for name in ADDED {
        verify(new::intrinsic(&format!("{name}\0")).is_none())?;
        verify(new::intrinsic(&name.to_ascii_lowercase()).is_none())?;
    }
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
        .chain(ADDED)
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

fn id(name: &str) -> Id {
    new::intrinsic(name).expect("required canonical identity")
}

fn edge(key: Key, value: Value) -> OwnProperty {
    OwnProperty {
        key,
        property: Property::Data {
            value,
            writable: false,
        },
        enumerable: false,
        configurable: false,
    }
}

fn object_property(name: &'static str, identity: &str) -> OwnProperty {
    edge(Key::String(name), Value::Object(id(identity)))
}

fn function(name: &'static str, length: f64) -> Vec<OwnProperty> {
    vec![
        edge(Key::String("length"), Value::NumberBits(length.to_bits())),
        edge(Key::String("name"), Value::String(name)),
    ]
}

// check: INTRINSIC-V17-SHAPE-1
#[test]
fn added_intrinsics_have_exact_edges_and_roles() -> Result<(), &'static str> {
    let tag = Key::Symbol(new::symbol("toStringTag").unwrap());
    let async_iterator = Key::Symbol(new::symbol("asyncIterator").unwrap());
    use Dispatch::{Absent, Native, ThrowTypeError};
    let mut inert = function("AsyncGeneratorFunction", 1.0);
    inert.push(object_property(
        "prototype",
        "AsyncGeneratorFunction.prototype",
    ));
    let shapes = [
        (
            "AsyncIterator.prototype",
            "Object.prototype",
            Absent,
            Absent,
            vec![edge(
                async_iterator,
                Value::Object(id("AsyncIterator.prototype[@@asyncIterator]")),
            )],
        ),
        (
            "AsyncIterator.prototype[@@asyncIterator]",
            "Function.prototype",
            Native,
            Absent,
            function("[Symbol.asyncIterator]", 0.0),
        ),
        (
            "AsyncGenerator.prototype",
            "AsyncIterator.prototype",
            Absent,
            Absent,
            vec![
                object_property("constructor", "AsyncGeneratorFunction.prototype"),
                object_property("next", "AsyncGenerator.prototype.next"),
                object_property("return", "AsyncGenerator.prototype.return"),
                object_property("throw", "AsyncGenerator.prototype.throw"),
                edge(tag, Value::String("AsyncGenerator")),
            ],
        ),
        (
            "AsyncGenerator.prototype.next",
            "Function.prototype",
            Native,
            Absent,
            function("next", 1.0),
        ),
        (
            "AsyncGenerator.prototype.return",
            "Function.prototype",
            Native,
            Absent,
            function("return", 1.0),
        ),
        (
            "AsyncGenerator.prototype.throw",
            "Function.prototype",
            Native,
            Absent,
            function("throw", 1.0),
        ),
        (
            "AsyncGeneratorFunction.prototype",
            "Function.prototype",
            Absent,
            Absent,
            vec![
                object_property("constructor", "InertAsyncGeneratorFunction"),
                object_property("prototype", "AsyncGenerator.prototype"),
                edge(tag, Value::String("AsyncGeneratorFunction")),
            ],
        ),
        (
            "InertAsyncGeneratorFunction",
            "InertFunction",
            ThrowTypeError,
            ThrowTypeError,
            inert,
        ),
    ];
    for (name, proto, call, construct, own) in shapes {
        let identity = id(name);
        let shape = new::object(identity);
        verify(identity.as_v16().is_none() && new::scalar_slot(identity).is_none())?;
        verify(shape.prototype == Some(id(proto)) && !shape.extensible)?;
        verify(shape.call == call && shape.construct == construct && shape.own == own)?;
        for member in &own {
            let selected = match member.key {
                Key::String(key) => new::own_string(identity, &utf16(key)),
                Key::Symbol(key) => new::own_symbol(identity, key),
            };
            verify(selected == Some(member))?;
        }
        for symbol in new::symbols() {
            verify(
                new::own_symbol(identity, *symbol)
                    == own.iter().find(|row| row.key == Key::Symbol(*symbol)),
            )?;
        }
        for key in [
            "constructor",
            "prototype",
            "name",
            "length",
            "return",
            "throw",
            "next",
            "@@asyncIterator",
            "",
            "next\0",
        ] {
            verify(
                new::own_string(identity, &utf16(key))
                    == own.iter().find(|row| row.key == Key::String(key)),
            )?;
        }
        verify(new::own_string(identity, &[0xd800]).is_none())?;
    }
    Ok(())
}
