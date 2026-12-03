#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v26 as v26;
use pigiron_intrinsic_manifest_v27 as v27;
use std::collections::HashSet;

// Extracted from the Callable table in spec/nodes/intrinsic-manifest-v27.md.
const CALLABLES: [(&str, u64, &str); 2] = [
    (
        "Object.defineProperties",
        0x4000_0000_0000_0000,
        "defineProperties",
    ),
    (
        "Object.getOwnPropertyDescriptors",
        0x3ff0_0000_0000_0000,
        "getOwnPropertyDescriptors",
    ),
];

const ERR: &str = "specgraph assertion";

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied { Ok(()) } else { Err(ERR) }
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn exact_miss_candidates(name: &str) -> Vec<String> {
    let middle = name
        .char_indices()
        .nth(name.chars().count() / 2)
        .map_or(0, |(offset, _)| offset);
    let (left, right) = name.split_at(middle);
    vec![
        left.into(),
        right.into(),
        format!("x{name}"),
        format!("{name}x"),
        format!("{left}\0{right}"),
        format!("{name}\0"),
        format!("{left}\u{feff}{right}"),
        format!("\u{feff}{name}"),
        name.to_ascii_lowercase(),
        name.to_ascii_uppercase(),
    ]
}

fn frozen_row(key: &'static str, value: v27::Value) -> v27::OwnProperty {
    v27::OwnProperty {
        key: v27::Key::String(key),
        enumerable: false,
        configurable: false,
        property: v27::Property::Data {
            value,
            writable: false,
        },
    }
}

fn check_value(expected: v26::Value, actual: v27::Value) -> bool {
    match (expected, actual) {
        (v26::Value::Undefined, v27::Value::Undefined) => true,
        (v26::Value::NumberBits(a), v27::Value::NumberBits(b)) => a == b,
        (v26::Value::String(a), v27::Value::String(b)) => a == b,
        (v26::Value::Symbol(a), v27::Value::Symbol(b)) => a == b,
        (v26::Value::Object(a), v27::Value::Object(b)) => check_id(Some(a), Some(b)),
        _ => false,
    }
}

fn check_id(expected: Option<v26::Id>, actual: Option<v27::Id>) -> bool {
    match (expected, actual) {
        (Some(a), Some(b)) => v27::intrinsic(a.name()) == Some(b),
        (None, None) => true,
        _ => false,
    }
}

fn check_row(expected: &v26::OwnProperty, actual: &v27::OwnProperty) -> bool {
    expected.key == actual.key
        && expected.enumerable == actual.enumerable
        && expected.configurable == actual.configurable
        && match (expected.property, actual.property) {
            (
                v26::Property::Data {
                    value: a,
                    writable: aw,
                },
                v27::Property::Data {
                    value: b,
                    writable: bw,
                },
            ) => aw == bw && check_value(a, b),
            (
                v26::Property::Accessor { get: ag, set: as_ },
                v27::Property::Accessor { get: bg, set: bs },
            ) => check_id(ag, bg) && check_id(as_, bs),
            _ => false,
        }
}

fn query_string(id: v27::Id, key: &[u16]) -> Option<&'static v27::OwnProperty> {
    v27::object(id).own.iter().find(|row| match row.key {
        v27::Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
        v27::Key::Symbol(_) => false,
    })
}

fn next_word(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn varied_utf16(name: &str, seed: &mut u64) -> Vec<Vec<u16>> {
    let mut candidates: Vec<_> = exact_miss_candidates(name)
        .iter()
        .map(|candidate| utf16(candidate))
        .collect();
    let original = utf16(name);
    candidates.push(original.clone());
    for point in [0, original.len() / 2, original.len()] {
        for code_unit in [0xd800, 0xdc00, 0xfffe, next_word(seed) as u16] {
            let mut changed = original.clone();
            changed.insert(point, code_unit);
            candidates.push(changed);
        }
    }
    candidates
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-ID-1, INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1
#[test]
fn canonical_names_are_unique_sorted_and_exact() -> Result<(), &'static str> {
    let former: Vec<_> = v26::objects().iter().map(|id| id.name()).collect();
    let mut expected = former.clone();
    expected.extend(CALLABLES.map(|(canonical, _, _)| canonical));
    expected.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let ids = v27::objects();
    let actual: Vec<_> = ids.iter().map(|id| id.name()).collect();

    verdict(
        v27::PROFILE == "locked-realm-bootstrap-v27"
            && former.len() == 229
            && former
                .windows(2)
                .all(|pair| pair[0].as_bytes() < pair[1].as_bytes())
            && actual.len() == 231
            && actual == expected
            && ids.iter().copied().collect::<HashSet<_>>().len() == 231
            && ids.iter().all(|id| v27::intrinsic(id.name()) == Some(*id))
            && actual.windows(3).any(|names| {
                names
                    == [
                        "Object.getOwnPropertyDescriptor",
                        "Object.getOwnPropertyDescriptors",
                        "Object.getOwnPropertyNames",
                    ]
            })
            && actual
                .windows(2)
                .any(|names| names == ["Object.defineProperties", "Object.defineProperty"])
            && CALLABLES.iter().all(|(canonical, _, _)| {
                v26::intrinsic(canonical).is_none()
                    && v27::intrinsic(canonical).is_some_and(|id| id.as_v26().is_none())
            }),
    )
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
#[test]
fn all_predecessor_objects_keep_identity_and_ordered_rows() -> Result<(), &'static str> {
    let mut lifted_ids = HashSet::new();
    for &former in v26::objects() {
        let lifted = v27::Id::from_v26(former);
        let expected = v26::object(former);
        let actual = v27::object(lifted);
        let inherited_rows: Vec<_> = actual
            .own
            .iter()
            .filter(|row| {
                former.name() != "Object"
                    || !CALLABLES
                        .iter()
                        .any(|&(_, _, key)| row.key == v27::Key::String(key))
            })
            .collect();

        verdict(
            lifted_ids.insert(lifted)
                && lifted.as_v26() == Some(former)
                && v27::intrinsic(former.name()) == Some(lifted)
                && lifted.name() == former.name()
                && check_id(expected.prototype, actual.prototype)
                && expected.call == actual.call
                && expected.construct == actual.construct
                && expected.extensible == actual.extensible
                && v26::scalar_slot(former) == v27::scalar_slot(lifted)
                && expected.own.len() == inherited_rows.len()
                && expected
                    .own
                    .iter()
                    .zip(inherited_rows)
                    .all(|(a, b)| check_row(a, b)),
        )?;
    }
    verdict(lifted_ids.len() == 229)
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1
#[test]
fn shared_array_to_string_referent_is_preserved() -> Result<(), &'static str> {
    fn former_value(owner: &str) -> Option<v26::Id> {
        let owner = v26::intrinsic(owner)?;
        match v26::own_string(owner, &utf16("toString"))?.property {
            v26::Property::Data {
                value: v26::Value::Object(id),
                ..
            } => Some(id),
            _ => None,
        }
    }
    fn lifted_value(owner: &str) -> Option<v27::Id> {
        let owner = v27::intrinsic(owner)?;
        match v27::own_string(owner, &utf16("toString"))?.property {
            v27::Property::Data {
                value: v27::Value::Object(id),
                ..
            } => Some(id),
            _ => None,
        }
    }

    let owners = ["Array.prototype", "TypedArray.prototype"];
    let former = former_value(owners[0]).ok_or("predecessor Array alias missing")?;
    verdict(
        former_value(owners[1]) == Some(former)
            && owners
                .iter()
                .all(|owner| lifted_value(owner) == Some(v27::Id::from_v26(former))),
    )
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-SHAPE-1
#[test]
fn new_callables_have_complete_frozen_metadata() -> Result<(), &'static str> {
    let owner = v27::intrinsic("Object").ok_or(ERR)?;
    let function = v27::intrinsic("Function.prototype").ok_or(ERR)?;
    let ordered_keys: Vec<_> = v27::object(owner).own.iter().map(|row| row.key).collect();
    use v27::Key::String as Key;

    verdict(
        ordered_keys
            .windows(2)
            .any(|keys| keys == [Key("defineProperties"), Key("defineProperty")])
            && ordered_keys.windows(3).any(|keys| {
                keys == [
                    Key("getOwnPropertyDescriptor"),
                    Key("getOwnPropertyDescriptors"),
                    Key("getOwnPropertyNames"),
                ]
            }),
    )?;
    for (canonical, length, key) in CALLABLES {
        let id = v27::intrinsic(canonical).ok_or(ERR)?;
        let callable = v27::object(id);
        let method_row = frozen_row(key, v27::Value::Object(id));
        verdict(
            v27::own_string(owner, &utf16(key)) == Some(&method_row)
                && v27::object(owner)
                    .own
                    .iter()
                    .filter(|row| row.key == Key(key))
                    .eq([&method_row])
                && callable.prototype == Some(function)
                && callable.call == v27::Dispatch::Native
                && callable.construct == v27::Dispatch::Absent
                && !callable.extensible
                && v27::scalar_slot(id).is_none()
                && callable.own
                    == [
                        frozen_row("length", v27::Value::NumberBits(length)),
                        frozen_row("name", v27::Value::String(key)),
                    ],
        )?;
    }
    Ok(())
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1
#[test]
fn global_recipes_and_symbols_preserve_predecessor_semantics() -> Result<(), &'static str> {
    let former = v26::initial_globals();
    let actual = v27::initial_globals();
    verdict(former.len() == 31 && actual.len() == former.len())?;
    for (a, b) in former.iter().zip(actual) {
        verdict(
            a.name == b.name
                && a.writable == b.writable
                && a.enumerable == b.enumerable
                && a.configurable == b.configurable
                && match (a.value, b.value) {
                    (v26::GlobalValue::Static(a), v27::GlobalValue::Static(b)) => check_value(a, b),
                    (v26::GlobalValue::CompartmentGlobal, v27::GlobalValue::CompartmentGlobal)
                    | (
                        v26::GlobalValue::CompartmentConstructor,
                        v27::GlobalValue::CompartmentConstructor,
                    ) => true,
                    _ => false,
                },
        )?;
    }
    let symbols: &[v26::SymbolId] = v27::symbols();
    verdict(symbols.len() == 13 && symbols == v26::symbols())?;
    for &symbol in symbols {
        verdict(v27::symbol(symbol.name()) == Some(symbol))?;
    }
    Ok(())
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1
#[test]
fn protection_matches_predecessor_on_known_and_generated_spellings() -> Result<(), &'static str> {
    let mut seed = 0x7a_2700_60;
    let names = v26::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain(v26::objects().iter().map(|id| id.name()))
        .chain(CALLABLES.iter().flat_map(|&(id, _, key)| [id, key]))
        .chain(["", "__proto__"]);
    for name in names {
        for key in varied_utf16(name, &mut seed) {
            verdict(v27::is_protected(&key) == v26::is_protected(&key))?;
        }
    }
    for unit in u16::MIN..=u16::MAX {
        verdict(v27::is_protected(&[unit]) == v26::is_protected(&[unit]))?;
    }
    for len in 0..128 {
        let key: Vec<_> = (0..len).map(|_| next_word(&mut seed) as u16).collect();
        verdict(v27::is_protected(&key) == v26::is_protected(&key))?;
    }
    Ok(())
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1
#[test]
fn all_queries_use_exact_own_keys_and_canonical_names() -> Result<(), &'static str> {
    let ids = v27::objects();
    let symbols = v26::symbols();
    let mut seed = 0x41_0060_27;
    for &symbol in symbols {
        for candidate in exact_miss_candidates(symbol.name()) {
            let expected = symbols
                .iter()
                .copied()
                .find(|expected| expected.name() == candidate);
            verdict(v27::symbol(&candidate) == expected)?;
        }
    }

    for &id in ids {
        for candidate in exact_miss_candidates(id.name()) {
            let expected = ids
                .iter()
                .copied()
                .find(|expected| expected.name() == candidate);
            verdict(v27::intrinsic(&candidate) == expected)?;
        }
        for &symbol in symbols {
            let expected = v27::object(id)
                .own
                .iter()
                .find(|row| row.key == v27::Key::Symbol(symbol));
            verdict(v27::own_symbol(id, symbol) == expected)?;
        }

        let own_keys = v27::object(id).own.iter().filter_map(|row| match row.key {
            v27::Key::String(key) => Some(key),
            v27::Key::Symbol(symbol) => Some(symbol.name()),
        });
        let proto_keys = v27::object(id).prototype.into_iter().flat_map(|proto| {
            v27::object(proto)
                .own
                .iter()
                .filter_map(|row| match row.key {
                    v27::Key::String(key) => Some(key),
                    v27::Key::Symbol(_) => None,
                })
        });
        for key in
            own_keys
                .chain(proto_keys)
                .chain(["", "defineProperties", "getOwnPropertyDescriptors"])
        {
            for units in varied_utf16(key, &mut seed) {
                verdict(v27::own_string(id, &units) == query_string(id, &units))?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJECT-DESCRIPTORS-ID-1, INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1
#[test]
fn plural_method_spellings_have_only_their_own_registrations() -> Result<(), &'static str> {
    let old_owner = v26::intrinsic("Object").ok_or("predecessor Object missing")?;
    let proto = v27::intrinsic("Object.prototype").ok_or(ERR)?;
    for ((canonical, _, key), singular) in CALLABLES
        .into_iter()
        .zip(["Object.defineProperty", "Object.getOwnPropertyDescriptor"])
    {
        let method = v27::intrinsic(canonical).ok_or(ERR)?;
        let singular = v27::intrinsic(singular).ok_or(ERR)?;
        let key_units = utf16(key);
        verdict(
            method != singular
                && v26::intrinsic(canonical).is_none()
                && v26::own_string(old_owner, &key_units).is_none()
                && v27::own_string(proto, &key_units).is_none()
                && v27::initial_globals().iter().all(|global| {
                    global.name != key
                        && global.name != canonical
                        && global.value != v27::GlobalValue::Static(v27::Value::Object(method))
                }),
        )?;
    }
    Ok(())
}
