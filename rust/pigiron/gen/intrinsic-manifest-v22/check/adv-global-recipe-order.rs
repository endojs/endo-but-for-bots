#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v21 as v21;
use pigiron_intrinsic_manifest_v22 as v22;

fn lift(value: v21::GlobalValue) -> v22::GlobalValue {
    match value {
        v21::GlobalValue::Static(value) => v22::GlobalValue::Static(match value {
            v21::Value::Undefined => v22::Value::Undefined,
            v21::Value::NumberBits(bits) => v22::Value::NumberBits(bits),
            v21::Value::String(name) => v22::Value::String(name),
            v21::Value::Object(id) => v22::Value::Object(v22::Id::from_v21(id)),
            v21::Value::Symbol(symbol) => v22::Value::Symbol(symbol),
        }),
        v21::GlobalValue::CompartmentGlobal => v22::GlobalValue::CompartmentGlobal,
        v21::GlobalValue::CompartmentConstructor => v22::GlobalValue::CompartmentConstructor,
    }
}

// check: INTRINSIC-TA-SET-ID-1
#[test]
fn bootstrap_global_recipes_keep_predecessor_positions() -> Result<(), &'static str> {
    let predecessor = v21::initial_globals();
    let current = v22::initial_globals();
    if predecessor.len() == 30
        && current.len() == 30
        && predecessor.iter().zip(current).all(|(old, new)| {
            new.name == old.name
                && new.value == lift(old.value)
                && new.writable == old.writable
                && new.enumerable == old.enumerable
                && new.configurable == old.configurable
        })
    {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
