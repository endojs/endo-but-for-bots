#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v10 as old;
use pigiron_intrinsic_manifest_v11::{
    Dispatch, Global, GlobalValue, Id, Key, OwnProperty, PROFILE, Property, SymbolId, Value,
    initial_globals, intrinsic, is_protected, object, objects, own_string, own_symbol, scalar_slot,
    symbol, symbols,
};
use std::collections::{BTreeSet, HashSet};

type Verdict = Result<(), &'static str>;

macro_rules! require {
    ($condition:expr, $($args:tt)+) => {
        if !$condition {
            eprintln!($($args)+);
            return Err("specgraph assertion");
        }
    };
}

struct Shape {
    name: &'static str,
    prototype: &'static str,
    call: Dispatch,
    construct: Dispatch,
    strings: &'static [&'static str],
    symbols: &'static [&'static str],
}

// The two Contract tables, extracted from intrinsic-manifest-v11.md.
const SHAPES: &[Shape] = &[
    Shape {
        name: "Set",
        prototype: "Function.prototype",
        call: Dispatch::Native,
        construct: Dispatch::Native,
        strings: &["length", "name", "prototype"],
        symbols: &["species"],
    },
    Shape {
        name: "Set.prototype",
        prototype: "Object.prototype",
        call: Dispatch::Absent,
        construct: Dispatch::Absent,
        strings: &[
            "constructor",
            "add",
            "clear",
            "delete",
            "entries",
            "forEach",
            "has",
            "keys",
            "size",
            "values",
        ],
        symbols: &["iterator", "toStringTag"],
    },
    Shape {
        name: "SetIteratorPrototype",
        prototype: "Iterator.prototype",
        call: Dispatch::Absent,
        construct: Dispatch::Absent,
        strings: &["next"],
        symbols: &["toStringTag"],
    },
];

const FUNCTIONS: &[(&str, &str, u32)] = &[
    ("Set.get [@@species]", "get [Symbol.species]", 0),
    ("Set.prototype.add", "add", 1),
    ("Set.prototype.clear", "clear", 0),
    ("Set.prototype.delete", "delete", 1),
    ("Set.prototype.entries", "entries", 0),
    ("Set.prototype.forEach", "forEach", 1),
    ("Set.prototype.has", "has", 1),
    ("Set.prototype.get size", "get size", 0),
    ("Set.prototype.values", "values", 0),
    ("SetIteratorPrototype.next", "next", 0),
];

const SYMBOL_NAMES: &[&str] = &[
    "asyncIterator",
    "hasInstance",
    "isConcatSpreadable",
    "iterator",
    "match",
    "matchAll",
    "replace",
    "search",
    "species",
    "split",
    "toPrimitive",
    "toStringTag",
    "unscopables",
];

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn id(name: &str) -> Result<Id, &'static str> {
    intrinsic(name).ok_or_else(|| {
        eprintln!("missing canonical object {name:?}");
        "specgraph assertion"
    })
}

fn symbol_id(name: &str) -> Result<SymbolId, &'static str> {
    symbol(name).ok_or_else(|| {
        eprintln!("missing canonical symbol {name:?}");
        "specgraph assertion"
    })
}

fn near_names(name: &str) -> Vec<String> {
    vec![
        name.to_ascii_lowercase(),
        name.to_ascii_uppercase(),
        name[..name
            .char_indices()
            .next_back()
            .map_or(0, |(offset, _)| offset)]
            .to_owned(),
        format!("{name}\0"),
        format!("\u{feff}{name}"),
        format!("{name}\u{10000}"),
        format!(" {name}"),
        format!("{name}."),
    ]
}

fn lift_value(value: old::Value) -> Value {
    match value {
        old::Value::Undefined => Value::Undefined,
        old::Value::NumberBits(bits) => Value::NumberBits(bits),
        old::Value::String(text) => Value::String(text),
        old::Value::Object(target) => Value::Object(Id::from_v10(target)),
        old::Value::Symbol(sym) => Value::Symbol(sym),
    }
}

fn lift_property(descriptor: &old::OwnProperty) -> OwnProperty {
    let property = match descriptor.property {
        old::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        old::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v10),
            set: set.map(Id::from_v10),
        },
    };
    OwnProperty {
        key: descriptor.key,
        enumerable: descriptor.enumerable,
        configurable: descriptor.configurable,
        property,
    }
}

fn frozen(key: Key, value: Value) -> OwnProperty {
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

fn getter(key: Key, name: &str) -> Result<OwnProperty, &'static str> {
    Ok(OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Accessor {
            get: Some(id(name)?),
            set: None,
        },
    })
}

fn length(n: u32) -> OwnProperty {
    frozen(
        Key::String("length"),
        Value::NumberBits(f64::from(n).to_bits()),
    )
}

fn new_surface(name: &str) -> Result<Vec<OwnProperty>, &'static str> {
    use Key::String as S;
    use Value::{Object as O, String as Text};
    Ok(match name {
        "Set" => vec![
            length(0),
            frozen(S("name"), Text("Set")),
            frozen(S("prototype"), O(id("Set.prototype")?)),
            getter(Key::Symbol(symbol_id("species")?), "Set.get [@@species]")?,
        ],
        "Set.prototype" => vec![
            frozen(S("constructor"), O(id("Set")?)),
            frozen(S("add"), O(id("Set.prototype.add")?)),
            frozen(S("clear"), O(id("Set.prototype.clear")?)),
            frozen(S("delete"), O(id("Set.prototype.delete")?)),
            frozen(S("entries"), O(id("Set.prototype.entries")?)),
            frozen(S("forEach"), O(id("Set.prototype.forEach")?)),
            frozen(S("has"), O(id("Set.prototype.has")?)),
            frozen(S("keys"), O(id("Set.prototype.values")?)),
            getter(S("size"), "Set.prototype.get size")?,
            frozen(S("values"), O(id("Set.prototype.values")?)),
            frozen(
                Key::Symbol(symbol_id("iterator")?),
                O(id("Set.prototype.values")?),
            ),
            frozen(Key::Symbol(symbol_id("toStringTag")?), Text("Set")),
        ],
        "SetIteratorPrototype" => vec![
            frozen(S("next"), O(id("SetIteratorPrototype.next")?)),
            frozen(Key::Symbol(symbol_id("toStringTag")?), Text("Set Iterator")),
        ],
        _ => return Err("test helper received an unknown shape"),
    })
}

// check: INTRINSIC-V11-ID-1
#[test]
fn exact_enumeration_and_bridge() -> Result<(), &'static str> {
    require!(
        PROFILE == "locked-realm-bootstrap-v11",
        "profile was {PROFILE:?}"
    );

    let additions: Vec<_> = SHAPES
        .iter()
        .map(|shape| shape.name)
        .chain(FUNCTIONS.iter().map(|&(name, _, _)| name))
        .collect();
    require!(additions.len() == 13, "the contract adds thirteen names");
    let mut names: Vec<_> = old::objects()
        .iter()
        .map(|target| target.name())
        .chain(additions.iter().copied())
        .collect();
    names.sort_unstable();
    require!(
        objects()
            .iter()
            .map(|target| target.name())
            .eq(names.iter().copied()),
        "the canonical enumeration differs from the exact byte-sorted merge"
    );
    let identities: HashSet<_> = objects().iter().copied().collect();
    require!(identities.len() == names.len(), "repeated canonical Id");

    for &target in objects() {
        let name = target.name();
        require!(intrinsic(name) == Some(target), "round trip for {name:?}");
        for variant in near_names(name) {
            let expected = names
                .binary_search(&variant.as_str())
                .ok()
                .map(|index| objects()[index]);
            require!(
                intrinsic(&variant) == expected,
                "exact canonical lookup for {variant:?}"
            );
        }
        let prior = old::intrinsic(name);
        require!(target.as_v10() == prior, "old view of {name:?}");
        if let Some(prior) = prior {
            require!(Id::from_v10(prior) == target, "canonical lift of {name:?}");
        }
    }
    for name in additions {
        require!(
            old::intrinsic(name).is_none(),
            "v10 admitted new name {name:?}"
        );
        require!(
            id(name)?.as_v10().is_none(),
            "new identity {name:?} reports v10 identity"
        );
    }
    for alias in [
        "Set.prototype.keys",
        "Set.prototype[@@iterator]",
        "Set.prototype.[@@iterator]",
    ] {
        require!(
            intrinsic(alias).is_none(),
            "alias became canonical: {alias}"
        );
    }
    require!(intrinsic("").is_none(), "empty canonical name");
    Ok(())
}

// check: INTRINSIC-V11-SHAPE-1
#[test]
fn new_objects_and_native_function_surfaces() -> Result<(), &'static str> {
    for shape in SHAPES {
        let target = id(shape.name)?;
        let actual = object(target);
        let ordered_keys: Vec<_> = shape
            .strings
            .iter()
            .map(|&key| Ok(Key::String(key)))
            .chain(
                shape
                    .symbols
                    .iter()
                    .map(|name| symbol_id(name).map(Key::Symbol)),
            )
            .collect::<Result<_, _>>()?;
        let expected = new_surface(shape.name)?;
        require!(
            actual.own.iter().map(|entry| entry.key).eq(ordered_keys),
            "{}: own key partition or order differs",
            shape.name
        );
        require!(
            actual.own == expected,
            "{}: own descriptors differ: {:?}",
            shape.name,
            actual.own
        );
        require!(
            actual.prototype == Some(id(shape.prototype)?),
            "{}: prototype edge",
            shape.name
        );
        require!(actual.call == shape.call, "{}: call dispatch", shape.name);
        require!(
            actual.construct == shape.construct,
            "{}: construct dispatch",
            shape.name
        );
        require!(!actual.extensible, "{}: extensibility", shape.name);
        require!(
            scalar_slot(target).is_none(),
            "{}: unexpected scalar slot",
            shape.name
        );
    }
    let function_prototype = id("Function.prototype")?;
    let mut native_ids = HashSet::new();
    for &(name, visible, arity) in FUNCTIONS {
        let target = id(name)?;
        let actual = object(target);
        require!(
            native_ids.insert(target),
            "duplicate native function identity: {name}"
        );
        require!(
            actual.own
                == [
                    length(arity),
                    frozen(Key::String("name"), Value::String(visible))
                ],
            "{name}: native function own descriptors differ: {:?}",
            actual.own
        );
        require!(
            actual.prototype == Some(function_prototype),
            "{name}: Function.prototype edge"
        );
        require!(
            actual.call == Dispatch::Native,
            "{name}: native call dispatch"
        );
        require!(
            actual.construct == Dispatch::Absent,
            "{name}: construct dispatch"
        );
        require!(!actual.extensible, "{name}: extensibility");
        require!(
            scalar_slot(target).is_none(),
            "{name}: unexpected scalar slot"
        );
    }
    require!(
        id("SetIteratorPrototype.next")? != id("MapIteratorPrototype.next")?,
        "Set and Map iterator next must have independent identities"
    );
    Ok(())
}

// check: INTRINSIC-V11-SHAPE-1
#[test]
fn predecessor_objects_and_slots_lift_exactly() -> Result<(), &'static str> {
    for &prior in old::objects() {
        let previous = old::object(prior);
        let target = Id::from_v10(prior);
        let actual = object(target);
        let name = prior.name();
        require!(
            actual.prototype == previous.prototype.map(Id::from_v10),
            "{name}: prototype"
        );
        require!(actual.call == previous.call, "{name}: call dispatch");
        require!(
            actual.construct == previous.construct,
            "{name}: construct dispatch"
        );
        require!(
            actual.extensible == previous.extensible,
            "{name}: extensibility"
        );
        let lifted: Vec<_> = previous.own.iter().map(lift_property).collect();
        require!(
            actual.own == lifted,
            "{name}: predecessor own entries differ: {:?}",
            actual.own
        );
        require!(
            scalar_slot(target) == old::scalar_slot(prior),
            "{name}: scalar slot"
        );
    }
    Ok(())
}

fn check_symbol_in_view(candidate: SymbolId) -> Verdict {
    require!(
        symbols().contains(&candidate) && symbol(candidate.name()) == Some(candidate),
        "unresolvable symbol edge {candidate:?}"
    );
    Ok(())
}

fn check_object_in_view(candidate: Id) -> Verdict {
    require!(
        objects().contains(&candidate) && intrinsic(candidate.name()) == Some(candidate),
        "unresolvable object edge {candidate:?}"
    );
    Ok(())
}

fn check_value_in_view(value: Value) -> Verdict {
    match value {
        Value::Object(candidate) => check_object_in_view(candidate),
        Value::Symbol(candidate) => check_symbol_in_view(candidate),
        Value::Undefined | Value::String(_) | Value::NumberBits(_) => Ok(()),
    }
}

// check: INTRINSIC-V11-SHAPE-1
#[test]
fn symbol_catalog_has_exact_bare_names_and_identities() -> Result<(), &'static str> {
    require!(
        symbols() == old::symbols(),
        "symbol identities or order changed"
    );
    require!(
        symbols()
            .iter()
            .map(|entry| entry.name())
            .eq(SYMBOL_NAMES.iter().copied()),
        "bare symbol names or order differ"
    );
    for (name, &identity) in SYMBOL_NAMES.iter().zip(symbols()) {
        require!(symbol(name) == Some(identity), "symbol round trip {name}");
        for variant in near_names(name).into_iter().chain([
            format!("Symbol.{name}"),
            format!("@@{name}"),
            format!("[Symbol.{name}]"),
        ]) {
            let expected = SYMBOL_NAMES
                .iter()
                .position(|&key| key == variant)
                .map(|i| symbols()[i]);
            require!(
                symbol(&variant) == expected,
                "exact symbol lookup {variant:?}"
            );
        }
    }
    require!(symbol("").is_none(), "empty symbol name");
    Ok(())
}

fn descriptor_for<'a>(entries: &'a [OwnProperty], key: &[u16]) -> Option<&'a OwnProperty> {
    entries.iter().find(|entry| match entry.key {
        Key::String(text) => text.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// check: INTRINSIC-V11-SHAPE-1
#[test]
fn exact_own_lookup_and_aliases() -> Result<(), &'static str> {
    let mut query_names = BTreeSet::new();
    for &target in objects() {
        for entry in object(target).own {
            if let Key::String(name) = entry.key {
                query_names.insert(name);
            }
        }
    }
    let queries: Vec<_> = query_names.iter().map(|name| utf16(name)).collect();
    for &target in objects() {
        let own = object(target).own;
        for query in &queries {
            require!(
                own_string(target, query) == descriptor_for(own, query),
                "{}: exact own string lookup for {:?}",
                target.name(),
                query
            );
        }
        for &key in symbols() {
            let expected = own.iter().find(|entry| entry.key == Key::Symbol(key));
            require!(
                own_symbol(target, key) == expected,
                "{}: exact symbol lookup for {}",
                target.name(),
                key.name()
            );
        }
    }

    let set = id("Set")?;
    let prototype = id("Set.prototype")?;
    let iterator = id("SetIteratorPrototype")?;
    for target in [set, prototype, iterator] {
        for entry in object(target).own {
            let Key::String(name) = entry.key else {
                continue;
            };
            let original = utf16(name);
            let malformed = [0xd800, 0xdc00];
            for unit in malformed {
                let mut invalid = original.clone();
                invalid.insert(original.len() / 2, unit);
                require!(
                    own_string(target, &invalid).is_none(),
                    "{}: accepted lone surrogate",
                    target.name()
                );
            }
            for variant in near_names(name) {
                let query = utf16(&variant);
                let expected = descriptor_for(object(target).own, &query);
                require!(
                    own_string(target, &query) == expected,
                    "{}: accepted inexact spelling {variant:?}",
                    target.name()
                );
            }
        }
        for name in [
            "",
            "Symbol.species",
            "Symbol.iterator",
            "Symbol.toStringTag",
            "@@species",
            "@@iterator",
            "@@toStringTag",
            "[Symbol.species]",
            "[Symbol.iterator]",
            "[Symbol.toStringTag]",
            "species",
            "iterator",
            "toStringTag",
        ] {
            require!(
                own_string(target, &utf16(name)).is_none(),
                "{}: symbol string spelling or empty key {name:?}",
                target.name()
            );
        }
    }

    for omitted in [
        "union",
        "intersection",
        "difference",
        "symmetricDifference",
        "isSubsetOf",
        "isSupersetOf",
        "isDisjointFrom",
    ] {
        require!(
            own_string(prototype, &utf16(omitted)).is_none(),
            "admitted {omitted}"
        );
    }
    for omitted in ["constructor", "iterator"] {
        require!(
            own_string(iterator, &utf16(omitted)).is_none(),
            "iterator prototype admitted {omitted}"
        );
    }
    require!(
        own_symbol(iterator, symbol_id("iterator")?).is_none(),
        "iterator property must be inherited"
    );
    let values = own_string(prototype, &utf16("values")).ok_or("specgraph assertion")?;
    let keys = own_string(prototype, &utf16("keys")).ok_or("specgraph assertion")?;
    let iter = own_symbol(prototype, symbol_id("iterator")?).ok_or("specgraph assertion")?;
    let entries = own_string(prototype, &utf16("entries")).ok_or("specgraph assertion")?;
    require!(
        values.property == keys.property
            && keys.property == iter.property
            && values.property != entries.property,
        "keys and Symbol.iterator must alias values, and entries must be distinct"
    );
    Ok(())
}

fn lift_global(recipe: &old::Global) -> Global {
    Global {
        name: recipe.name,
        value: match recipe.value {
            old::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            old::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            old::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        },
        writable: recipe.writable,
        enumerable: recipe.enumerable,
        configurable: recipe.configurable,
    }
}

// check: INTRINSIC-V11-GLOBALS-1
#[test]
fn global_order_flags_and_protected_names() -> Result<(), &'static str> {
    let set = Global {
        name: "Set",
        value: GlobalValue::Static(Value::Object(id("Set")?)),
        writable: false,
        enumerable: false,
        configurable: false,
    };
    let mut expected: Vec<_> = old::initial_globals().iter().map(lift_global).collect();
    let index = expected
        .iter()
        .position(|recipe| recipe.name == "String")
        .ok_or("qualified predecessor is missing the String recipe")?;
    require!(
        index > 0 && expected[index - 1].name == "Reflect",
        "expected predecessor recipe order"
    );
    expected.insert(index, set);
    require!(
        initial_globals() == expected,
        "initial global recipe order, flags or values differ"
    );
    for name in expected
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function"])
    {
        require!(
            is_protected(&utf16(name)),
            "unprotected exact name {name:?}"
        );
        for variant in near_names(name) {
            let candidate = utf16(&variant);
            let protected = variant == "Set" || old::is_protected(&candidate);
            require!(
                is_protected(&candidate) == protected,
                "protected near miss {variant:?}"
            );
        }
        let mut candidate = utf16(name);
        candidate.push(0xdc00);
        require!(
            !is_protected(&candidate),
            "accepted malformed suffix on {name}"
        );
    }
    for candidate in [
        vec![],
        vec![0xd800],
        utf16("Set.prototype"),
        utf16("SetIteratorPrototype"),
    ] {
        require!(!is_protected(&candidate), "protected a miss {candidate:?}");
    }
    for &target in objects() {
        let candidate = utf16(target.name());
        require!(
            is_protected(&candidate) == (target.name() == "Set" || old::is_protected(&candidate)),
            "protected result changed for {}",
            target.name()
        );
    }
    Ok(())
}

// check: INTRINSIC-V11-GLOBALS-1
#[test]
fn all_object_symbol_descriptor_and_recipe_edges_close() -> Result<(), &'static str> {
    for &target in objects() {
        let mut ancestors = HashSet::from([target]);
        let mut base = object(target).prototype;
        while let Some(parent) = base {
            check_object_in_view(parent)?;
            require!(
                ancestors.insert(parent),
                "prototype cycle from {}",
                target.name()
            );
            base = object(parent).prototype;
        }
        for descriptor in object(target).own {
            if let Key::Symbol(key) = descriptor.key {
                check_symbol_in_view(key)?;
            }
            match descriptor.property {
                Property::Data { value, .. } => check_value_in_view(value)?,
                Property::Accessor { get, set } => {
                    for accessor in [get, set].into_iter().flatten() {
                        check_object_in_view(accessor)?;
                    }
                }
            }
        }
    }
    for recipe in initial_globals() {
        if let GlobalValue::Static(value) = recipe.value {
            check_value_in_view(value)?;
        }
    }
    Ok(())
}
