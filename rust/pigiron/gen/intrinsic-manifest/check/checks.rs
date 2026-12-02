#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashSet};

use pigiron_intrinsic_manifest::{
    initial_globals, intrinsic, is_protected, object, objects, own_string, own_symbol, symbol,
    symbols, Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, SymbolId, Value,
    PROFILE,
};

const WELL_KNOWN: &[&str] = &[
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

const GLOBAL_NAMES: &[&str] = &[
    "globalThis",
    "Infinity",
    "NaN",
    "undefined",
    "AggregateError",
    "Array",
    "ArrayBuffer",
    "Compartment",
    "Error",
    "EvalError",
    "Map",
    "Object",
    "Promise",
    "RangeError",
    "ReferenceError",
    "Reflect",
    "Symbol",
    "SyntaxError",
    "TypeError",
    "Uint8Array",
    "URIError",
    "harden",
    "lockdown",
];

// The Shape table, with native Error rows expanded and policy encoded as data.
const ROWS: &[(&str, &str, &str)] = &[
    ("Object.prototype", "—", "constructor=Object, hasOwnProperty/1, isPrototypeOf/1, propertyIsEnumerable/1, toLocaleString/0, toString/0, valueOf/0"),
    ("Function.prototype fn(0, \"\")", "Object.prototype", "arguments and caller accessors (each getter and setter = ThrowTypeError), constructor=InertFunction, apply/2, bind/1, call/1, toString/0, @hasInstance/1"),
    ("ThrowTypeError", "Function.prototype", "ThrowTypeError call, Absent construct, length=0, name=\"\""),
    ("InertFunction inert(1, \"Function\")", "Function.prototype", "prototype=Function.prototype"),
    ("InertAsyncFunction inert(1, \"AsyncFunction\")", "InertFunction", "prototype=AsyncFunction.prototype"),
    ("AsyncFunction.prototype", "Function.prototype", "constructor=InertAsyncFunction, @toStringTag=\"AsyncFunction\""),
    ("Object ctor(1)", "Function.prototype", "prototype=Object.prototype, create/2, defineProperty/3, freeze/1, getOwnPropertyDescriptor/2, getPrototypeOf/1, isExtensible/1, isFrozen/1, keys/1, preventExtensions/1, setPrototypeOf/2"),
    ("Reflect", "Object.prototype", "ownKeys/1, @toStringTag=\"Reflect\""),
    ("Array ctor(1)", "Function.prototype", "prototype=Array.prototype"),
    ("Array.prototype", "Object.prototype", "length=0, constructor=Array"),
    ("Map new(0)", "Function.prototype", "prototype=Map.prototype"),
    ("Map.prototype", "Object.prototype", "constructor=Map, delete/1, get/1, has/1, set/2, get size, @toStringTag=\"Map\""),
    ("ArrayBuffer new(1)", "Function.prototype", "prototype=ArrayBuffer.prototype"),
    ("ArrayBuffer.prototype", "Object.prototype", "constructor=ArrayBuffer, get byteLength, @toStringTag=\"ArrayBuffer\""),
    ("TypedArray inert(0, \"TypedArray\")", "Function.prototype", "prototype=TypedArray.prototype"),
    ("TypedArray.prototype", "Object.prototype", "constructor=TypedArray, get buffer, get byteLength, get byteOffset, get length, subarray/2, get @toStringTag"),
    ("Uint8Array new(3)", "TypedArray", "prototype=Uint8Array.prototype, BYTES_PER_ELEMENT=1"),
    ("Uint8Array.prototype", "TypedArray.prototype", "constructor=Uint8Array, BYTES_PER_ELEMENT=1"),
    ("Symbol ctor(0), with ThrowTypeError construct", "Function.prototype", "prototype=Symbol.prototype, for/1, keyFor/1, then all well-known symbol string properties in symbol enumeration order"),
    ("Symbol.prototype", "Object.prototype", "constructor=Symbol, get description, toString/0, valueOf/0, @toPrimitive/1, @toStringTag=\"Symbol\""),
    ("Promise new(1)", "Function.prototype", "prototype=Promise.prototype, get @species"),
    ("Promise.prototype", "Object.prototype", "constructor=Promise, then/2, @toStringTag=\"Promise\""),
    ("Error ctor(1)", "Function.prototype", "prototype=Error.prototype"),
    ("Error.prototype", "Object.prototype", "constructor=Error, message=\"\", name=\"Error\", toString/0"),
    ("EvalError ctor(1)", "Error", "prototype=EvalError.prototype"),
    ("RangeError ctor(1)", "Error", "prototype=RangeError.prototype"),
    ("ReferenceError ctor(1)", "Error", "prototype=ReferenceError.prototype"),
    ("SyntaxError ctor(1)", "Error", "prototype=SyntaxError.prototype"),
    ("TypeError ctor(1)", "Error", "prototype=TypeError.prototype"),
    ("URIError ctor(1)", "Error", "prototype=URIError.prototype"),
    ("EvalError.prototype", "Error.prototype", "constructor=EvalError, message=\"\", name=\"EvalError\""),
    ("RangeError.prototype", "Error.prototype", "constructor=RangeError, message=\"\", name=\"RangeError\""),
    ("ReferenceError.prototype", "Error.prototype", "constructor=ReferenceError, message=\"\", name=\"ReferenceError\""),
    ("SyntaxError.prototype", "Error.prototype", "constructor=SyntaxError, message=\"\", name=\"SyntaxError\""),
    ("TypeError.prototype", "Error.prototype", "constructor=TypeError, message=\"\", name=\"TypeError\""),
    ("URIError.prototype", "Error.prototype", "constructor=URIError, message=\"\", name=\"URIError\""),
    ("AggregateError ctor(2)", "Error", "prototype=AggregateError.prototype"),
    ("AggregateError.prototype", "Error.prototype", "constructor=AggregateError, message=\"\", name=\"AggregateError\""),
    ("Compartment.prototype", "Object.prototype", "evaluate/1, get globalThis"),
    ("harden fn(1, \"harden\")", "Function.prototype", "—"),
    ("lockdown fn(0, \"lockdown\")", "Function.prototype", "—"),
];

type Verdict = Result<(), &'static str>;

const ASSERTION: &str = "specgraph assertion";
const ORACLE: &str = "invalid shape oracle";

fn require(condition: bool) -> Verdict {
    condition.then_some(()).ok_or(ASSERTION)
}

fn id(name: &str) -> Result<Id, &'static str> {
    intrinsic(name).ok_or(ASSERTION)
}

fn sym(name: &str) -> Result<SymbolId, &'static str> {
    symbol(name).ok_or(ASSERTION)
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

#[derive(Debug, Eq, PartialEq)]
enum ExpectedValue {
    Number(u64),
    String(String),
    Object(String),
    Symbol(String),
}

#[derive(Debug, Eq, PartialEq)]
enum ExpectedProperty {
    Data(ExpectedValue),
    Accessor(String, Option<String>),
}

#[derive(Debug)]
struct ExpectedObject {
    prototype: Option<&'static str>,
    call: Dispatch,
    construct: Dispatch,
    properties: Vec<(String, ExpectedProperty)>,
}

fn number(value: u32) -> ExpectedValue {
    ExpectedValue::Number(f64::from(value).to_bits())
}

fn data(key: &str, value: ExpectedValue) -> (String, ExpectedProperty) {
    (key.to_owned(), ExpectedProperty::Data(value))
}

fn function(
    prototype: Option<&'static str>,
    length: u32,
    name: &str,
    call: Dispatch,
    construct: Dispatch,
) -> ExpectedObject {
    ExpectedObject {
        prototype,
        call,
        construct,
        properties: vec![
            data("length", number(length)),
            data("name", ExpectedValue::String(name.to_owned())),
        ],
    }
}

fn quoted(value: &str) -> Result<&str, &'static str> {
    value
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .ok_or(ORACLE)
}

fn method_names(owner: &str, key: &str, getter: bool) -> (String, String) {
    let prefix = if getter { "get " } else { "" };
    if let Some(symbol_name) = key.strip_prefix('@') {
        let separator = if getter { ".get " } else { "" };
        (
            format!("{owner}{separator}[@@{symbol_name}]"),
            format!("{prefix}[Symbol.{symbol_name}]"),
        )
    } else {
        (format!("{owner}.{prefix}{key}"), format!("{prefix}{key}"))
    }
}

fn parse_shape() -> Result<BTreeMap<String, ExpectedObject>, &'static str> {
    let mut result = BTreeMap::new();
    for &(policy, prototype, tail) in ROWS {
        let prototype = (prototype != "—").then_some(prototype);
        let (owner, mut shape) = if let Some((owner, policy)) = policy.split_once(' ') {
            let (kind, args) = policy.split_once('(').ok_or(ORACLE)?;
            let (args, override_policy) = args.split_once(')').ok_or(ORACLE)?;
            let (length, name) = match args.split_once(", ") {
                Some((length, name)) => (length, quoted(name)?),
                None => (args, owner),
            };
            let length = length.parse().map_err(|_| ORACLE)?;
            let (call, construct) = match (kind, override_policy) {
                ("ctor", "") => (Dispatch::Native, Dispatch::Native),
                ("ctor", ", with ThrowTypeError construct") => {
                    (Dispatch::Native, Dispatch::ThrowTypeError)
                }
                ("new", "") => (Dispatch::ThrowTypeError, Dispatch::Native),
                ("fn", "") => (Dispatch::Native, Dispatch::Absent),
                ("inert", "") => (Dispatch::ThrowTypeError, Dispatch::ThrowTypeError),
                _ => return Err(ORACLE),
            };
            (owner, function(prototype, length, name, call, construct))
        } else {
            (
                policy,
                ExpectedObject {
                    prototype,
                    call: Dispatch::Absent,
                    construct: Dispatch::Absent,
                    properties: Vec::new(),
                },
            )
        };

        for entry in tail.split(", ") {
            if entry == "—" {
                continue;
            }
            if entry == "ThrowTypeError call" {
                shape.call = Dispatch::ThrowTypeError;
                continue;
            }
            if entry == "Absent construct" {
                shape.construct = Dispatch::Absent;
                continue;
            }
            if entry == "arguments and caller accessors (each getter and setter = ThrowTypeError)" {
                for key in ["arguments", "caller"] {
                    shape.properties.push((
                        key.to_owned(),
                        ExpectedProperty::Accessor(
                            "ThrowTypeError".to_owned(),
                            Some("ThrowTypeError".to_owned()),
                        ),
                    ));
                }
                continue;
            }
            if entry == "then all well-known symbol string properties in symbol enumeration order" {
                shape.properties.extend(
                    WELL_KNOWN
                        .iter()
                        .map(|name| data(name, ExpectedValue::Symbol((*name).to_owned()))),
                );
                continue;
            }
            if let Some((key, value)) = entry.split_once('=') {
                let value = if value.starts_with('"') {
                    ExpectedValue::String(quoted(value)?.to_owned())
                } else if let Ok(value) = value.parse() {
                    number(value)
                } else {
                    ExpectedValue::Object(value.to_owned())
                };
                shape.properties.push(data(key, value));
                continue;
            }

            let (key, length, getter) = if let Some(key) = entry.strip_prefix("get ") {
                (key, 0, true)
            } else if let Some((key, length)) = entry.split_once('/') {
                (key, length.parse().map_err(|_| ORACLE)?, false)
            } else {
                return Err(ORACLE);
            };
            let (canonical, name) = method_names(owner, key, getter);
            let function = function(
                Some("Function.prototype"),
                length,
                &name,
                Dispatch::Native,
                Dispatch::Absent,
            );
            if result.insert(canonical.clone(), function).is_some() {
                return Err(ORACLE);
            }
            let property = if getter {
                ExpectedProperty::Accessor(canonical, None)
            } else {
                ExpectedProperty::Data(ExpectedValue::Object(canonical))
            };
            shape.properties.push((key.to_owned(), property));
        }

        if result.insert(owner.to_owned(), shape).is_some() {
            return Err(ORACLE);
        }
    }
    Ok(result)
}

fn compare_property(expected: &ExpectedProperty, actual: Property) -> Verdict {
    match (expected, actual) {
        (
            ExpectedProperty::Data(value),
            Property::Data {
                value: actual,
                writable: false,
            },
        ) => match value {
            ExpectedValue::Number(bits) => require(actual == Value::NumberBits(*bits)),
            ExpectedValue::String(expected) => {
                require(matches!(actual, Value::String(text) if text == expected))
            }
            ExpectedValue::Object(name) => require(actual == Value::Object(id(name)?)),
            ExpectedValue::Symbol(name) => require(actual == Value::Symbol(sym(name)?)),
        },
        (ExpectedProperty::Accessor(getter, setter), Property::Accessor { get, set }) => {
            require(get == Some(id(getter)?) && set == setter.as_deref().map(id).transpose()?)
        }
        _ => Err(ASSERTION),
    }
}

fn compare_key(expected: &str, actual: Key) -> Verdict {
    if let Some(name) = expected.strip_prefix('@') {
        require(actual == Key::Symbol(sym(name)?))
    } else {
        require(matches!(actual, Key::String(name) if name == expected))
    }
}

fn lookup(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(name) => own_string(id, &utf16(name)),
        Key::Symbol(symbol) => own_symbol(id, symbol),
    }
}

// check: INTRINSIC-ID-1
#[test]
fn exact_canonical_id_inventory() -> Result<(), &'static str> {
    let expected = parse_shape()?;
    require(PROFILE == "locked-realm-bootstrap-v1")?;
    require(
        objects()
            .iter()
            .map(|id| id.name())
            .eq(expected.keys().map(String::as_str)),
    )?;
    require(objects().iter().collect::<HashSet<_>>().len() == expected.len())?;

    for &listed in objects() {
        require(intrinsic(listed.name()) == Some(listed))?;
        for alias in [
            format!(" {}", listed.name()),
            format!("{}\0", listed.name()),
            format!("%{}%", listed.name()),
        ] {
            require(intrinsic(&alias).is_none())?;
        }
    }
    for miss in [
        "Reflect.OwnKeys",
        "Map.Prototype",
        "Compartment",
        "",
        "Map.prototype.GET",
    ] {
        require(intrinsic(miss).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-SHAPE-1, INTRINSIC-CLOSED-1, INTRINSIC-SYMBOL-1
#[test]
fn complete_ordered_shape_matches_every_row() -> Result<(), &'static str> {
    let expected = parse_shape()?;
    for (name, shape) in expected {
        let identity = id(&name)?;
        let actual = object(identity);
        require(actual.prototype == shape.prototype.map(id).transpose()?)?;
        require(actual.call == shape.call && actual.construct == shape.construct)?;
        require(!actual.extensible && actual.own.len() == shape.properties.len())?;
        for ((key, expected), descriptor) in shape.properties.iter().zip(actual.own) {
            compare_key(key, descriptor.key)?;
            require(!descriptor.enumerable && !descriptor.configurable)?;
            compare_property(expected, descriptor.property)?;
            require(lookup(identity, descriptor.key) == Some(descriptor))?;
        }
    }
    Ok(())
}

fn expected_lookup<'a>(properties: &'a [OwnProperty], query: &[u16]) -> Option<&'a OwnProperty> {
    properties.iter().find(|property| {
        matches!(property.key, Key::String(name) if name.encode_utf16().eq(query.iter().copied()))
    })
}

fn next_random(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

// check: INTRINSIC-SHAPE-1, INTRINSIC-SYMBOL-1
#[test]
fn lookup_matches_exact_own_utf16_and_symbol_identity() -> Result<(), &'static str> {
    let expected = parse_shape()?;
    let mut rng = 0x4ca09237;
    for (name, shape) in expected {
        let identity = id(&name)?;
        let properties = object(identity).own;
        for symbol_name in WELL_KNOWN {
            let canonical = sym(symbol_name)?;
            let key = format!("@{symbol_name}");
            let expected = shape.properties.iter().position(|(name, _)| name == &key);
            require(
                own_symbol(identity, canonical) == expected.and_then(|index| properties.get(index)),
            )?;
            for imitation in [
                key,
                format!("@@{symbol_name}"),
                format!("Symbol.{symbol_name}"),
                format!("[Symbol.{symbol_name}]"),
            ] {
                require(own_string(identity, &utf16(&imitation)).is_none())?;
            }
        }
        for descriptor in properties {
            if let Key::String(name) = descriptor.key {
                let exact = utf16(name);
                for index in 0..=exact.len() {
                    let mut longer = exact.clone();
                    longer.insert(index, 0);
                    require(own_string(identity, &longer) == expected_lookup(properties, &longer))?;
                    for replacement in [0x20, 0xd800, 0xdfff, u16::MAX] {
                        let mut altered = exact.clone();
                        if let Some(unit) = altered.get_mut(index) {
                            *unit = replacement;
                        } else {
                            altered.push(replacement);
                        }
                        require(
                            own_string(identity, &altered) == expected_lookup(properties, &altered),
                        )?;
                    }
                }
                let uppercase = utf16(&name.to_ascii_uppercase());
                require(
                    own_string(identity, &uppercase) == expected_lookup(properties, &uppercase),
                )?;
            }
        }
        for query in [vec![], vec![0xd800], vec![0xdc00], vec![0xd800, 0xdc00]] {
            require(own_string(identity, &query).is_none())?;
        }
        for _ in 0..24 {
            let len = next_random(&mut rng) % 8;
            let query: Vec<_> = (0..len).map(|_| next_random(&mut rng) as u16).collect();
            require(own_string(identity, &query) == expected_lookup(properties, &query))?;
        }
    }
    require(own_string(id("Uint8Array.prototype")?, &utf16("subarray")).is_none())?;
    require(own_string(id("Map")?, &utf16("toString")).is_none())?;
    require(own_symbol(id("Uint8Array.prototype")?, sym("toStringTag")?).is_none())?;
    Ok(())
}

fn edges(identity: Id) -> impl Iterator<Item = Id> {
    let entry = object(identity);
    entry
        .prototype
        .into_iter()
        .chain(entry.own.iter().flat_map(|descriptor| {
            let edges = match descriptor.property {
                Property::Data {
                    value: Value::Object(value),
                    ..
                } => [Some(value), None],
                Property::Accessor { get, set } => [get, set],
                Property::Data { .. } => [None, None],
            };
            edges.into_iter().flatten()
        }))
}

fn visits(start: Id, universe: &HashSet<Id>) -> Result<HashSet<Id>, &'static str> {
    let mut visited = HashSet::new();
    let mut pending = vec![start];
    while let Some(identity) = pending.pop() {
        require(universe.contains(&identity))?;
        if visited.insert(identity) {
            pending.extend(edges(identity));
        }
    }
    Ok(visited)
}

// check: INTRINSIC-CLOSED-1
#[test]
fn closed_frozen_graph_certifies_only_canonical_objects() -> Result<(), &'static str> {
    let universe: HashSet<_> = objects().iter().copied().collect();
    let symbol_universe: HashSet<_> = symbols().iter().copied().collect();
    for &identity in &universe {
        let entry = object(identity);
        require(!entry.extensible && edges(identity).all(|edge| universe.contains(&edge)))?;
        for descriptor in entry.own {
            require(!descriptor.configurable)?;
            if let Key::Symbol(key) = descriptor.key {
                require(symbol_universe.contains(&key))?;
            }
            if let Property::Data { value, writable } = descriptor.property {
                require(!writable)?;
                if let Value::Symbol(symbol) = value {
                    require(symbol_universe.contains(&symbol))?;
                }
            }
        }
        let mut chain = HashSet::from([identity]);
        let mut prototype = entry.prototype;
        while let Some(next) = prototype {
            require(universe.contains(&next) && chain.insert(next))?;
            prototype = object(next).prototype;
        }
    }

    let promise = id("Promise")?;
    let promise_prototype = id("Promise.prototype")?;
    require(edges(promise).any(|edge| edge == promise_prototype))?;
    require(edges(promise_prototype).any(|edge| edge == promise))?;
    require(visits(promise, &universe)?.contains(&promise_prototype))?;
    let symbol_prototype = id("Symbol.prototype")?;
    require(
        visits(symbol_prototype, &universe)?.contains(&id("Symbol.prototype.get description")?),
    )?;
    for dynamic in [
        "Compartment",
        "globalThis",
        "Map instance",
        "ArrayBuffer instance",
    ] {
        require(intrinsic(dynamic).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-SYMBOL-1
#[test]
fn exact_well_known_symbol_inventory_round_trips() -> Result<(), &'static str> {
    require(
        symbols()
            .iter()
            .map(|id| id.name())
            .eq(WELL_KNOWN.iter().copied()),
    )?;
    require(symbols().iter().collect::<HashSet<_>>().len() == WELL_KNOWN.len())?;
    let symbol_constructor = id("Symbol")?;
    for &canonical in symbols() {
        let name = canonical.name();
        require(symbol(name) == Some(canonical))?;
        for invalid in [
            format!("Symbol.{name}"),
            name.to_ascii_uppercase(),
            format!("{name}\0"),
        ] {
            require(symbol(&invalid).is_none())?;
        }
        require(
            own_string(symbol_constructor, &utf16(name))
                == Some(&OwnProperty {
                    key: Key::String(name),
                    enumerable: false,
                    configurable: false,
                    property: Property::Data {
                        value: Value::Symbol(canonical),
                        writable: false,
                    },
                }),
        )?;
    }
    for invalid in ["Iterator", "dispose", "asyncDispose", ""] {
        require(symbol(invalid).is_none())?;
    }
    require(sym("iterator")? != sym("toStringTag")?)
}

fn protected_oracle(query: &[u16]) -> bool {
    GLOBAL_NAMES
        .iter()
        .copied()
        .chain(["eval", "Function"])
        .any(|name| name.encode_utf16().eq(query.iter().copied()))
}

// check: INTRINSIC-GLOBALS-1, INTRINSIC-ID-1
#[test]
fn exact_global_recipes_and_protected_names() -> Result<(), &'static str> {
    require(initial_globals().len() == GLOBAL_NAMES.len())?;
    for (&name, recipe) in GLOBAL_NAMES.iter().zip(initial_globals()) {
        let value = match name {
            "globalThis" => GlobalValue::CompartmentGlobal,
            "Compartment" => GlobalValue::CompartmentConstructor,
            "Infinity" => GlobalValue::Static(Value::NumberBits(0x7ff0_0000_0000_0000)),
            "NaN" => GlobalValue::Static(Value::NumberBits(0x7ff8_0000_0000_0000)),
            "undefined" => GlobalValue::Static(Value::Undefined),
            name => GlobalValue::Static(Value::Object(id(name)?)),
        };
        require(
            *recipe
                == Global {
                    name,
                    value,
                    writable: false,
                    enumerable: false,
                    configurable: false,
                },
        )?;
    }
    for name in GLOBAL_NAMES.iter().copied().chain(["eval", "Function"]) {
        let query = utf16(name);
        require(is_protected(&query))?;
        for index in 0..query.len() {
            let mut altered = query.clone();
            altered[index] = 0xd800;
            require(!is_protected(&altered))?;
            altered.remove(index);
            require(is_protected(&altered) == protected_oracle(&altered))?;
        }
        for alias in [
            name.to_ascii_uppercase(),
            name.to_ascii_lowercase(),
            format!("{name} "),
            format!(" {name}"),
            format!("{name}\0"),
        ] {
            let query = utf16(&alias);
            require(is_protected(&query) == protected_oracle(&query))?;
        }
    }
    for public_name in [
        "Eval",
        "__proto__",
        "map",
        "Map ",
        "constructor",
        "AsyncFunction",
        "TypedArray",
        "",
    ] {
        require(!is_protected(&utf16(public_name)))?;
    }
    require(!is_protected(&[0xd800]) && !is_protected(&[0xdc00]))?;
    require(
        initial_globals()
            .iter()
            .all(|recipe| !matches!(recipe.name, "eval" | "Function")),
    )?;

    let map = id("Map")?;
    let map_recipe = initial_globals()
        .iter()
        .find(|recipe| recipe.name == "Map")
        .ok_or(ASSERTION)?;
    let constructor = own_string(id("Map.prototype")?, &utf16("constructor")).ok_or(ASSERTION)?;
    require(map_recipe.value == GlobalValue::Static(Value::Object(map)))?;
    compare_property(
        &ExpectedProperty::Data(ExpectedValue::Object("Map".to_owned())),
        constructor.property,
    )
}

// check: INTRINSIC-AUTHORITY-1, INTRINSIC-GLOBALS-1
#[test]
fn canonical_authority_edges_expose_only_shared_dispatch() -> Result<(), &'static str> {
    let compartment = id("Compartment.prototype")?;
    let entry = object(compartment);
    require(
        entry
            .own
            .iter()
            .map(|prop| prop.key)
            .eq([Key::String("evaluate"), Key::String("globalThis")]),
    )?;
    require(own_string(compartment, &utf16("constructor")).is_none())?;
    for (name, length) in [
        ("Compartment.prototype.evaluate", 1),
        ("Compartment.prototype.get globalThis", 0),
    ] {
        let identity = id(name)?;
        let dispatch = object(identity);
        require(dispatch.call == Dispatch::Native && dispatch.construct == Dispatch::Absent)?;
        let metadata = own_string(identity, &utf16("length")).ok_or(ASSERTION)?;
        compare_property(&ExpectedProperty::Data(number(length)), metadata.property)?;
        require(
            initial_globals()
                .iter()
                .all(|recipe| recipe.value != GlobalValue::Static(Value::Object(identity))),
        )?;
    }
    let inert = id("InertFunction")?;
    let inert_async = id("InertAsyncFunction")?;
    require(inert != inert_async)?;
    for (prototype, identity) in [
        ("Function.prototype", inert),
        ("AsyncFunction.prototype", inert_async),
    ] {
        let descriptor = own_string(id(prototype)?, &utf16("constructor")).ok_or(ASSERTION)?;
        require(
            descriptor.property
                == Property::Data {
                    value: Value::Object(identity),
                    writable: false,
                },
        )?;
        let inert_object = object(identity);
        require(
            inert_object.call == Dispatch::ThrowTypeError
                && inert_object.construct == Dispatch::ThrowTypeError,
        )?;
        require(
            initial_globals()
                .iter()
                .all(|recipe| recipe.value != GlobalValue::Static(Value::Object(identity))),
        )?;
    }
    require(
        ["eval", "Function", "AsyncFunction", "Compartment"]
            .into_iter()
            .all(|name| intrinsic(name).is_none()),
    )?;
    for name in ["harden", "lockdown"] {
        let identity = id(name)?;
        require(
            object(identity).call == Dispatch::Native
                && object(identity).construct == Dispatch::Absent,
        )?;
        require(initial_globals().iter().any(|recipe| {
            recipe.name == name && recipe.value == GlobalValue::Static(Value::Object(identity))
        }))?;
    }
    Ok(())
}
