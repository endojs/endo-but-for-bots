#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

#[derive(Debug, Eq, PartialEq)]
enum ValueFields {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(&'static str),
    Symbol(current::SymbolId),
}

#[derive(Debug, Eq, PartialEq)]
enum DescriptorFields {
    Data {
        value: ValueFields,
        writable: bool,
    },
    Accessor {
        get: Option<&'static str>,
        set: Option<&'static str>,
    },
}

fn previous_value(value: previous::Value) -> ValueFields {
    match value {
        previous::Value::Undefined => ValueFields::Undefined,
        previous::Value::NumberBits(bits) => ValueFields::NumberBits(bits),
        previous::Value::String(text) => ValueFields::String(text),
        previous::Value::Object(id) => ValueFields::Object(id.name()),
        previous::Value::Symbol(id) => ValueFields::Symbol(id),
    }
}

fn current_value(value: current::Value) -> ValueFields {
    match value {
        current::Value::Undefined => ValueFields::Undefined,
        current::Value::NumberBits(bits) => ValueFields::NumberBits(bits),
        current::Value::String(text) => ValueFields::String(text),
        current::Value::Object(id) => ValueFields::Object(id.name()),
        current::Value::Symbol(id) => ValueFields::Symbol(id),
    }
}

fn previous_descriptor(property: previous::Property) -> DescriptorFields {
    match property {
        previous::Property::Data { value, writable } => DescriptorFields::Data {
            value: previous_value(value),
            writable,
        },
        previous::Property::Accessor { get, set } => DescriptorFields::Accessor {
            get: get.map(previous::Id::name),
            set: set.map(previous::Id::name),
        },
    }
}

fn current_descriptor(property: current::Property) -> DescriptorFields {
    match property {
        current::Property::Data { value, writable } => DescriptorFields::Data {
            value: current_value(value),
            writable,
        },
        current::Property::Accessor { get, set } => DescriptorFields::Accessor {
            get: get.map(current::Id::name),
            set: set.map(current::Id::name),
        },
    }
}

// check: INTRINSIC-OBJENUM-GRAPH-1
#[test]
fn retained_descriptors_preserve_each_public_field() -> Result<(), &'static str> {
    for &predecessor in previous::objects() {
        let before = previous::object(predecessor);
        let successor = current::intrinsic(predecessor.name()).ok_or("specgraph assertion")?;
        let after = current::object(successor);
        let expected = before.own.iter().map(|row| {
            (
                row.key,
                row.enumerable,
                row.configurable,
                previous_descriptor(row.property),
            )
        });
        let actual = after
            .own
            .iter()
            .filter(|row| {
                predecessor.name() != "Object"
                    || !matches!(row.key, current::Key::String("entries" | "values"))
            })
            .map(|row| {
                (
                    row.key,
                    row.enumerable,
                    row.configurable,
                    current_descriptor(row.property),
                )
            });
        if !actual.eq(expected) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
