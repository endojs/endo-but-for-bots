#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v30::{
    Dispatch, Global, GlobalValue, Id, Key, Object, OwnProperty, Property, Value, intrinsic,
    symbols,
};

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn compare<T: Eq>(left: T, right: T, equal: bool) -> Result<(), &'static str> {
    verdict(
        (left == right) == equal
            && (right == left) == equal
            && (left != right) != equal
            && (right != left) != equal,
    )
}

fn distinct<T: Copy + Eq>(values: &[T]) -> Result<(), &'static str> {
    for (index, &left) in values.iter().enumerate() {
        for (other, &right) in values.iter().enumerate() {
            compare(left, right, index == other)?;
        }
    }
    Ok(())
}

fn ids() -> Result<(Id, Id), &'static str> {
    let entries = intrinsic("Object.entries").ok_or("missing Object.entries fixture")?;
    let values = intrinsic("Object.values").ok_or("missing Object.values fixture")?;
    Ok((entries, values))
}

fn stored_text(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

fn data(value: Value) -> Property {
    Property::Data {
        value,
        writable: true,
    }
}

fn row(key: &'static str, value: Value) -> OwnProperty {
    OwnProperty {
        key: Key::String(key),
        enumerable: true,
        configurable: true,
        property: data(value),
    }
}

// check: INTRINSIC-OBJENUM-EQUALITY-1
#[test]
fn value_equality_matches_variants_and_exact_payloads() -> Result<(), &'static str> {
    let (entries, values) = ids()?;
    let [first_symbol, second_symbol, ..] = symbols() else {
        return Err("missing two symbol fixtures");
    };
    distinct(&[
        Value::Undefined,
        Value::NumberBits(0),
        Value::String("suffix\0é"),
        Value::Object(entries),
        Value::Symbol(*first_symbol),
    ])?;
    for bit in 0..64 {
        compare(Value::NumberBits(0), Value::NumberBits(1u64 << bit), false)?;
    }
    let nan = Value::NumberBits(0x7ff8_0000_0000_0019);
    compare(nan, nan, true)?;
    compare(nan, Value::NumberBits(0x7ff8_0000_0000_0018), false)?;
    compare(
        Value::String("suffix\0é"),
        Value::String(stored_text("suffix\0é")),
        true,
    )?;
    compare(
        Value::String("suffix\0é"),
        Value::String("suffix\0ê"),
        false,
    )?;
    compare(Value::String("suffix\0é"), Value::String("suffix\0"), false)?;
    compare(Value::Object(entries), Value::Object(values), false)?;
    compare(
        Value::Symbol(*first_symbol),
        Value::Symbol(*second_symbol),
        false,
    )
}

// check: INTRINSIC-OBJENUM-EQUALITY-1
#[test]
fn property_equality_matches_both_descriptor_fields() -> Result<(), &'static str> {
    let (entries, values) = ids()?;
    let value = Value::String("payload");
    let baseline = data(value);
    compare(baseline, data(Value::String(stored_text("payload"))), true)?;
    compare(baseline, data(Value::String("payloae")), false)?;
    compare(
        baseline,
        Property::Data {
            value,
            writable: false,
        },
        false,
    )?;
    let accessor = Property::Accessor {
        get: Some(entries),
        set: Some(values),
    };
    compare(baseline, accessor, false)?;
    compare(accessor, accessor, true)?;
    for get in [None, Some(values)] {
        compare(
            accessor,
            Property::Accessor {
                get,
                set: Some(values),
            },
            false,
        )?;
    }
    for set in [None, Some(entries)] {
        compare(
            accessor,
            Property::Accessor {
                get: Some(entries),
                set,
            },
            false,
        )?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-EQUALITY-1
#[test]
fn own_property_equality_matches_key_flags_and_property() -> Result<(), &'static str> {
    let [first_symbol, second_symbol, ..] = symbols() else {
        return Err("missing two symbol fixtures");
    };
    let baseline = row(first_symbol.name(), Value::NumberBits(0));
    let with_key = |key| OwnProperty { key, ..baseline };
    compare(
        baseline,
        with_key(Key::String(stored_text(first_symbol.name()))),
        true,
    )?;
    compare(baseline, with_key(Key::String("")), false)?;
    let symbol_row = with_key(Key::Symbol(*first_symbol));
    compare(baseline, symbol_row, false)?;
    compare(symbol_row, symbol_row, true)?;
    compare(symbol_row, with_key(Key::Symbol(*second_symbol)), false)?;
    for changed in [
        OwnProperty {
            enumerable: false,
            ..baseline
        },
        OwnProperty {
            configurable: false,
            ..baseline
        },
        OwnProperty {
            property: data(Value::NumberBits(1)),
            ..baseline
        },
    ] {
        compare(baseline, changed, false)?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-EQUALITY-1
#[test]
fn object_equality_matches_metadata_and_ordered_own_rows() -> Result<(), &'static str> {
    let (entries, values) = ids()?;
    let first = row("alpha", Value::Undefined);
    let second = row("beta", Value::NumberBits(0));
    let own: &'static [OwnProperty] = Box::leak(Box::new([first, second]));
    let baseline = Object {
        prototype: Some(entries),
        call: Dispatch::Native,
        construct: Dispatch::ThrowTypeError,
        extensible: true,
        own,
    };
    let equal_own: &'static [OwnProperty] = Box::leak(Box::new([
        row(stored_text("alpha"), Value::Undefined),
        row(stored_text("beta"), Value::NumberBits(0)),
    ]));
    verdict(!std::ptr::eq(own.as_ptr(), equal_own.as_ptr()))?;
    compare(
        baseline,
        Object {
            own: equal_own,
            ..baseline
        },
        true,
    )?;
    for changed in [
        Object {
            prototype: None,
            ..baseline
        },
        Object {
            prototype: Some(values),
            ..baseline
        },
        Object {
            call: Dispatch::Absent,
            ..baseline
        },
        Object {
            call: Dispatch::ThrowTypeError,
            ..baseline
        },
        Object {
            construct: Dispatch::Absent,
            ..baseline
        },
        Object {
            construct: Dispatch::Native,
            ..baseline
        },
        Object {
            extensible: false,
            ..baseline
        },
        Object {
            own: &own[..1],
            ..baseline
        },
        Object {
            own: Box::leak(Box::new([second, first])),
            ..baseline
        },
        Object {
            own: Box::leak(Box::new([first, row("beta", Value::NumberBits(1))])),
            ..baseline
        },
        Object {
            own: Box::leak(Box::new([
                OwnProperty {
                    enumerable: false,
                    ..first
                },
                second,
            ])),
            ..baseline
        },
    ] {
        compare(baseline, changed, false)?;
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-EQUALITY-1
#[test]
fn global_value_equality_matches_recipe_variant_and_static_value() -> Result<(), &'static str> {
    distinct(&[
        GlobalValue::Static(Value::NumberBits(0)),
        GlobalValue::CompartmentGlobal,
        GlobalValue::CompartmentConstructor,
    ])?;
    compare(
        GlobalValue::Static(Value::NumberBits(0)),
        GlobalValue::Static(Value::NumberBits(1 << 63)),
        false,
    )
}

// check: INTRINSIC-OBJENUM-EQUALITY-1
#[test]
fn global_equality_matches_name_recipe_and_each_flag() -> Result<(), &'static str> {
    let baseline = Global {
        name: "global",
        value: GlobalValue::Static(Value::Undefined),
        writable: true,
        enumerable: true,
        configurable: true,
    };
    compare(
        baseline,
        Global {
            name: stored_text("global"),
            ..baseline
        },
        true,
    )?;
    for changed in [
        Global {
            name: "globaL",
            ..baseline
        },
        Global {
            value: GlobalValue::CompartmentGlobal,
            ..baseline
        },
        Global {
            writable: false,
            ..baseline
        },
        Global {
            enumerable: false,
            ..baseline
        },
        Global {
            configurable: false,
            ..baseline
        },
    ] {
        compare(baseline, changed, false)?;
    }
    Ok(())
}
