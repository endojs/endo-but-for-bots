#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v32 as v32;
use pigiron_intrinsic_manifest_v33::{
    self as v33,
    Dispatch::{self, Absent, Native},
    Global, GlobalValue, Id, Key, Object, OwnProperty, Property, Value,
};

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

struct Addition {
    name: &'static str,
    prototype: &'static str,
    call: Dispatch,
    construct: Dispatch,
    keys: &'static [&'static str],
    length: Option<u64>,
}

// Data extracted from the node's Added records table.
const ADDITIONS: &[Addition] = &[
    Addition {
        name: "WeakMap",
        prototype: "Function.prototype",
        call: Native,
        construct: Native,
        keys: &["length", "name", "prototype"],
        length: Some(0x0000000000000000),
    },
    Addition {
        name: "WeakMap.prototype",
        prototype: "Object.prototype",
        call: Absent,
        construct: Absent,
        keys: &[
            "constructor",
            "delete",
            "get",
            "has",
            "set",
            "Symbol.toStringTag",
        ],
        length: None,
    },
    Addition {
        name: "WeakMap.prototype.delete",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        keys: &["length", "name"],
        length: Some(0x3ff0000000000000),
    },
    Addition {
        name: "WeakMap.prototype.get",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        keys: &["length", "name"],
        length: Some(0x3ff0000000000000),
    },
    Addition {
        name: "WeakMap.prototype.has",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        keys: &["length", "name"],
        length: Some(0x3ff0000000000000),
    },
    Addition {
        name: "WeakMap.prototype.set",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        keys: &["length", "name"],
        length: Some(0x4000000000000000),
    },
    Addition {
        name: "WeakSet",
        prototype: "Function.prototype",
        call: Native,
        construct: Native,
        keys: &["length", "name", "prototype"],
        length: Some(0x0000000000000000),
    },
    Addition {
        name: "WeakSet.prototype",
        prototype: "Object.prototype",
        call: Absent,
        construct: Absent,
        keys: &["constructor", "add", "delete", "has", "Symbol.toStringTag"],
        length: None,
    },
    Addition {
        name: "WeakSet.prototype.add",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        keys: &["length", "name"],
        length: Some(0x3ff0000000000000),
    },
    Addition {
        name: "WeakSet.prototype.delete",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        keys: &["length", "name"],
        length: Some(0x3ff0000000000000),
    },
    Addition {
        name: "WeakSet.prototype.has",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        keys: &["length", "name"],
        length: Some(0x3ff0000000000000),
    },
];
const ABSENT_IDS: &[&str] = &[
    "weakMap",
    "WeakSet.prototype.get",
    "WeakMap.prototype[@@toStringTag]",
    "WeakMap\0",
];

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

// check: INTRINSIC-WEAK-IDS-1
#[test]
fn enumerates_and_round_trips_the_exact_id_union() -> Result<(), &'static str> {
    let mut names: Vec<_> = v32::objects().iter().map(|id| id.name()).collect();
    names.extend(ADDITIONS.iter().map(|row| row.name));
    names.sort_unstable();
    verdict(
        v33::PROFILE == "locked-realm-bootstrap-v33"
            && v32::objects().len() == 258
            && v33::objects().len() == 269
            && names
                .into_iter()
                .eq(v33::objects().iter().map(|id| id.name()))
            && v32::objects().iter().copied().all(|old| {
                let lifted = Id::from_v32(old);
                lifted.name() == old.name()
                    && lifted.as_v32() == Some(old)
                    && v33::intrinsic(old.name()) == Some(lifted)
                    && v33::objects().contains(&lifted)
            })
            && ADDITIONS.iter().all(|row| {
                v33::intrinsic(row.name).is_some_and(|id| {
                    id.name() == row.name && id.as_v32().is_none() && v33::objects().contains(&id)
                })
            }),
    )
}

// check: INTRINSIC-WEAK-IDS-1
#[test]
fn rejects_noncanonical_id_vectors() -> Result<(), &'static str> {
    verdict(ABSENT_IDS.iter().all(|name| v33::intrinsic(name).is_none()))
}

fn lift_value(old: v32::Value) -> Value {
    match old {
        v32::Value::Undefined => Value::Undefined,
        v32::Value::NumberBits(bits) => Value::NumberBits(bits),
        v32::Value::String(value) => Value::String(value),
        v32::Value::Object(id) => Value::Object(Id::from_v32(id)),
        v32::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_property(old: &v32::OwnProperty) -> OwnProperty {
    let property = match old.property {
        v32::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v32::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v32),
            set: set.map(Id::from_v32),
        },
    };
    OwnProperty {
        key: old.key,
        enumerable: old.enumerable,
        configurable: old.configurable,
        property,
    }
}

fn lift_global(old: &v32::Global) -> Global {
    let value = match old.value {
        v32::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        v32::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v32::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: old.name,
        value,
        writable: old.writable,
        enumerable: old.enumerable,
        configurable: old.configurable,
    }
}

fn lookup(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(key) => v33::own_string(id, &utf16(key)),
        Key::Symbol(key) => v33::own_symbol(id, key),
    }
}

// check: INTRINSIC-WEAK-LIFT-1
#[test]
fn preserves_the_complete_inherited_graph() -> Result<(), &'static str> {
    verdict(
        v33::symbols() == v32::symbols()
            && v32::symbols()
                .iter()
                .copied()
                .all(|id| v33::symbol(id.name()) == Some(id))
            && v33::symbol("Symbol.unknown").is_none()
            && v32::objects().iter().copied().all(|old_id| {
                let old = v32::object(old_id);
                let new_id = Id::from_v32(old_id);
                let new = v33::object(new_id);
                new.prototype == old.prototype.map(Id::from_v32)
                    && new.call == old.call
                    && new.construct == old.construct
                    && new.extensible == old.extensible
                    && v33::scalar_slot(new_id) == v32::scalar_slot(old_id)
                    && new
                        .own
                        .iter()
                        .copied()
                        .eq(old.own.iter().map(lift_property))
                    && old.own.iter().all(|old_prop| {
                        lookup(new_id, old_prop.key).copied() == Some(lift_property(old_prop))
                    })
            })
            && v33::initial_globals()
                .get(..v32::initial_globals().len())
                .is_some_and(|prefix| {
                    prefix
                        .iter()
                        .copied()
                        .eq(v32::initial_globals().iter().map(lift_global))
                }),
    )
}

fn expected_value(row: &Addition, key: &str) -> Option<Value> {
    let (parent, name) = row.name.rsplit_once('.').unwrap_or(("", row.name));
    match key {
        "length" => row.length.map(Value::NumberBits),
        "name" => Some(Value::String(name)),
        "prototype" => v33::intrinsic(&format!("{}.prototype", row.name)).map(Value::Object),
        "constructor" => v33::intrinsic(parent).map(Value::Object),
        "Symbol.toStringTag" => Some(Value::String(parent)),
        method => v33::intrinsic(&format!("{}.{}", row.name, method)).map(Value::Object),
    }
}

fn expected_property(row: &Addition, key: &'static str) -> Option<OwnProperty> {
    let value = expected_value(row, key)?;
    let key = if key == "Symbol.toStringTag" {
        Key::Symbol(v32::symbol("toStringTag")?)
    } else {
        Key::String(key)
    };
    Some(OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    })
}

// check: INTRINSIC-WEAK-SHAPE-1
#[test]
fn reflects_every_weak_record_and_typed_descriptor() -> Result<(), &'static str> {
    let Some(iterator) = v32::symbol("iterator") else {
        return Err("predecessor is missing Symbol.iterator");
    };
    verdict(ADDITIONS.iter().all(|row| {
        let Some(id) = v33::intrinsic(row.name) else {
            return false;
        };
        let Object {
            prototype,
            call,
            construct,
            extensible,
            own,
        } = *v33::object(id);
        prototype.is_some_and(|id| id.name() == row.prototype)
            && call == row.call
            && construct == row.construct
            && !extensible
            && v33::scalar_slot(id).is_none()
            && own.len() == row.keys.len()
            && own.iter().zip(row.keys).all(|(actual, key)| {
                expected_property(row, key).is_some_and(|expected| {
                    *actual == expected && lookup(id, expected.key) == Some(&expected)
                })
            })
            && v33::own_string(id, &utf16("toStringTag")).is_none()
            && v33::own_string(id, &utf16("@@toStringTag")).is_none()
            && v33::own_symbol(id, iterator).is_none()
    }))
}

// check: INTRINSIC-WEAK-GLOBALS-1
#[test]
fn appends_only_the_two_constructor_recipes_and_protects_exact_names() -> Result<(), &'static str> {
    let old = v32::initial_globals();
    let new = v33::initial_globals();
    verdict(
        old.len() == 37
            && new.len() == 39
            && new[..37].iter().copied().eq(old.iter().map(lift_global))
            && new[37..]
                .iter()
                .zip(["WeakMap", "WeakSet"])
                .all(|(actual, name)| {
                    v33::intrinsic(name).is_some_and(|ctor| {
                        *actual
                            == Global {
                                name,
                                value: GlobalValue::Static(Value::Object(ctor)),
                                writable: false,
                                enumerable: false,
                                configurable: false,
                            }
                            && v33::is_protected(&utf16(name))
                    })
                })
            && [
                "WeakMap.prototype",
                "WeakSet\0",
                "WeakRef",
                "FinalizationRegistry",
            ]
            .iter()
            .all(|name| !v33::is_protected(&utf16(name))),
    )
}

fn next_sample(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

// check: INTRINSIC-WEAK-GLOBALS-1
#[test]
fn extends_protection_only_for_exact_added_utf16_names() -> Result<(), &'static str> {
    let mut state = 0x93a2_4ce5;
    let seeds = v32::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain(ADDITIONS.iter().map(|row| row.name));
    let weak_map = utf16("WeakMap");
    let weak_set = utf16("WeakSet");
    let expected = |name: &[u16]| name == weak_map || name == weak_set || v32::is_protected(name);
    for seed in seeds {
        let name = utf16(seed);
        if v33::is_protected(&name) != expected(&name) {
            return verdict(false);
        }
        for _ in 0..64 {
            let mut probe = name.clone();
            let insert_at = next_sample(&mut state) as usize % (probe.len() + 1);
            probe.insert(insert_at, next_sample(&mut state) as u16);
            if v33::is_protected(&probe) != expected(&probe) {
                return verdict(false);
            }
        }
        for end in 0..name.len() {
            let probe = &name[..end];
            if v33::is_protected(probe) != expected(probe) {
                return verdict(false);
            }
        }
    }
    Ok(())
}
