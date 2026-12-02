#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashSet};

use pigiron_intrinsic_manifest::{
    initial_globals, intrinsic, is_protected, object, objects, own_string, own_symbol, symbol,
    symbols, Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value, PROFILE,
};

const FAIL: &str = "specgraph assertion";
type Verdict = Result<(), &'static str>;

fn check(condition: bool) -> Verdict {
    if condition {
        Ok(())
    } else {
        Err(FAIL)
    }
}

// Extracted from the contract's Shape table. The model expands the table's
// constructor, error-family, method and getter notation below.
const SHAPE: &[(&str, &str, &str)] = &[
    ("Object.prototype", "—", "constructor=Object, hasOwnProperty/1, isPrototypeOf/1, propertyIsEnumerable/1, toLocaleString/0, toString/0, valueOf/0"),
    ("Function.prototype fn(0, \"\")", "Object.prototype", "arguments and caller accessors (each getter and setter = ThrowTypeError), constructor=InertFunction, apply/2, bind/1, call/1, toString/0, @hasInstance/1"),
    ("ThrowTypeError", "Function.prototype", "ThrowTypeError call, Absent construct, length=0, name=\"\""),
    ("InertFunction inert(1, \"Function\")", "Function.prototype", "prototype=Function.prototype"),
    ("InertAsyncFunction inert(1, \"AsyncFunction\")", "InertFunction", "prototype=AsyncFunction.prototype"),
    ("AsyncFunction.prototype", "Function.prototype", "constructor=InertAsyncFunction, @toStringTag=\"AsyncFunction\""),
    ("Object ctor(1)", "Function.prototype", "prototype=Object.prototype, create/2, defineProperty/3, freeze/1, getOwnPropertyDescriptor/2, getPrototypeOf/1, isExtensible/1, isFrozen/1, keys/1, preventExtensions/1, setPrototypeOf/2"),
    ("Reflect", "Object.prototype", "ownKeys/1, @toStringTag=\"Reflect\""),
    ("Array ctor(1)", "Function.prototype", "prototype=Array.prototype"),
    ("Array.prototype", "Object.prototype", "length=0, constructor=Array, join/1, map/1"),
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
    ("String ctor(1)", "Function.prototype", "prototype=String.prototype"),
    ("String.prototype", "Object.prototype", "length=0, constructor=String, toString/0, valueOf/0"),
    ("Error ctor(1)", "Function.prototype", "prototype=Error.prototype"),
    ("Error.prototype", "Object.prototype", "constructor=Error, message=\"\", name=\"Error\", toString/0"),
    ("each native Error X ctor(1)", "Error", "prototype=X.prototype"),
    ("each native Error X.prototype", "Error.prototype", "constructor=X, message=\"\", name=\"X\" (substitute X)"),
    ("AggregateError ctor(2)", "Error", "prototype=AggregateError.prototype"),
    ("AggregateError.prototype", "Error.prototype", "constructor=AggregateError, message=\"\", name=\"AggregateError\""),
    ("Compartment.prototype", "Object.prototype", "evaluate/1, get globalThis"),
    ("harden fn(1, \"harden\")", "Function.prototype", "—"),
    ("lockdown fn(0, \"lockdown\")", "Function.prototype", "—"),
];

const SYMBOLS: &[&str] = &[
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

const GLOBALS: &[&str] = &[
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
    "String",
    "Symbol",
    "SyntaxError",
    "TypeError",
    "Uint8Array",
    "URIError",
    "harden",
    "lockdown",
];

const NATIVE_ERRORS: &[&str] = &[
    "EvalError",
    "RangeError",
    "ReferenceError",
    "SyntaxError",
    "TypeError",
    "URIError",
];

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

#[derive(Debug, Eq, PartialEq)]
struct ExpectedObject {
    prototype: Option<String>,
    call: Dispatch,
    construct: Dispatch,
    own: Vec<(String, ExpectedProperty)>,
}

fn number(value: f64) -> ExpectedValue {
    ExpectedValue::Number(value.to_bits())
}

fn data(key: &str, value: ExpectedValue) -> (String, ExpectedProperty) {
    (key.to_owned(), ExpectedProperty::Data(value))
}

fn reference(name: &str) -> ExpectedValue {
    ExpectedValue::Object(name.to_owned())
}

fn string(value: &str) -> ExpectedValue {
    ExpectedValue::String(value.to_owned())
}

fn function(
    prototype: &str,
    length: f64,
    name: &str,
    call: Dispatch,
    construct: Dispatch,
) -> ExpectedObject {
    ExpectedObject {
        prototype: Some(prototype.to_owned()),
        call,
        construct,
        own: vec![data("length", number(length)), data("name", string(name))],
    }
}

fn model() -> Result<BTreeMap<String, ExpectedObject>, &'static str> {
    use Dispatch::{Absent, Native, ThrowTypeError};

    let mut graph = BTreeMap::new();
    let mut rows = Vec::new();
    for &(identity, prototype, own) in SHAPE {
        if identity.starts_with("each native Error X") {
            for name in NATIVE_ERRORS {
                rows.push((
                    identity
                        .trim_start_matches("each native Error ")
                        .replace('X', name),
                    prototype.to_owned(),
                    own.replace(" (substitute X)", "").replace('X', name),
                ));
            }
        } else {
            rows.push((identity.to_owned(), prototype.to_owned(), own.to_owned()));
        }
    }
    for (policy, prototype, own) in rows {
        let (id, qualifier) = policy.split_once(' ').unwrap_or((&policy, ""));
        let mut item = ExpectedObject {
            prototype: (prototype != "—").then_some(prototype.clone()),
            call: Absent,
            construct: Absent,
            own: Vec::new(),
        };
        if id == "ThrowTypeError" {
            item.call = ThrowTypeError;
        } else if !qualifier.is_empty() {
            let (kind, args) = qualifier.split_once('(').ok_or("malformed model policy")?;
            let (args, suffix) = args.split_once(')').ok_or("malformed model arguments")?;
            let (length, name) = args.split_once(", ").unwrap_or((args, id));
            let length = length.parse().map_err(|_| "malformed model arity")?;
            let (call, construct) = match (kind, suffix) {
                ("ctor", ", with ThrowTypeError construct") => (Native, ThrowTypeError),
                ("ctor", "") => (Native, Native),
                ("new", "") => (ThrowTypeError, Native),
                ("fn", "") => (Native, Absent),
                ("inert", "") => (ThrowTypeError, ThrowTypeError),
                _ => return Err("unknown model policy"),
            };
            item = function(&prototype, length, name.trim_matches('"'), call, construct);
        }

        for term in own.split(", ") {
            if term == "—" || term == "ThrowTypeError call" || term == "Absent construct" {
                continue;
            }
            if term == "arguments and caller accessors (each getter and setter = ThrowTypeError)" {
                item.own.extend(["arguments", "caller"].map(|key| {
                    (
                        key.to_owned(),
                        ExpectedProperty::Accessor(
                            "ThrowTypeError".to_owned(),
                            Some("ThrowTypeError".to_owned()),
                        ),
                    )
                }));
            } else if term
                == "then all well-known symbol string properties in symbol enumeration order"
            {
                item.own.extend(
                    SYMBOLS
                        .iter()
                        .map(|name| data(name, ExpectedValue::Symbol((*name).to_owned()))),
                );
            } else if let Some(key) = term.strip_prefix("get ") {
                let (key_id, getter_name) = function_key(key);
                let getter_id = format!("{id}.get {key_id}");
                graph.insert(
                    getter_id.clone(),
                    function(
                        "Function.prototype",
                        0.0,
                        &format!("get {getter_name}"),
                        Native,
                        Absent,
                    ),
                );
                item.own
                    .push((key.to_owned(), ExpectedProperty::Accessor(getter_id, None)));
            } else if let Some((key, value)) = term.split_once('=') {
                let value = if value.starts_with('"') {
                    string(value.trim_matches('"'))
                } else if let Ok(value) = value.parse() {
                    number(value)
                } else {
                    reference(value)
                };
                item.own.push(data(key, value));
            } else if let Some((key, length)) = term.split_once('/') {
                let (key_id, name) = function_key(key);
                let method_id = if key.starts_with('@') {
                    format!("{id}{key_id}")
                } else {
                    format!("{id}.{key_id}")
                };
                graph.insert(
                    method_id.clone(),
                    function(
                        "Function.prototype",
                        length.parse().map_err(|_| "malformed model method arity")?,
                        &name,
                        Native,
                        Absent,
                    ),
                );
                item.own.push(data(key, reference(&method_id)));
            } else {
                return Err("unknown own descriptor notation");
            }
        }
        graph.insert(id.to_owned(), item);
    }
    Ok(graph)
}

fn function_key(key: &str) -> (String, String) {
    match key.strip_prefix('@') {
        Some(symbol) => (format!("[@@{symbol}]"), format!("[Symbol.{symbol}]")),
        None => (key.to_owned(), key.to_owned()),
    }
}

fn key_label(key: Key) -> String {
    match key {
        Key::String(name) => name.to_owned(),
        Key::Symbol(value) => format!("@{}", value.name()),
    }
}

fn expected_value(value: Value) -> Result<ExpectedValue, &'static str> {
    match value {
        Value::NumberBits(bits) => Ok(ExpectedValue::Number(bits)),
        Value::String(name) => Ok(string(name)),
        Value::Object(id) => Ok(reference(id.name())),
        Value::Symbol(id) => Ok(ExpectedValue::Symbol(id.name().to_owned())),
        Value::Undefined => Err(FAIL),
    }
}

fn expected_property(descriptor: &OwnProperty) -> Result<ExpectedProperty, &'static str> {
    match descriptor.property {
        Property::Data { value, .. } => Ok(ExpectedProperty::Data(expected_value(value)?)),
        Property::Accessor { get, set } => Ok(ExpectedProperty::Accessor(
            get.ok_or(FAIL)?.name().to_owned(),
            set.map(|id| id.name().to_owned()),
        )),
    }
}

fn own(id: Id, key: &str) -> Option<&'static OwnProperty> {
    own_string(id, &key.encode_utf16().collect::<Vec<_>>())
}

fn lookup(name: &str) -> Result<Id, &'static str> {
    intrinsic(name).ok_or(FAIL)
}

// check: INTRINSIC-ID-1
#[test]
fn complete_canonical_inventory() -> Result<(), &'static str> {
    let expected = model()?;
    if expected.len() != 92 {
        return Err("incorrect independent model inventory size");
    }
    check(PROFILE == "locked-realm-bootstrap-v1")?;
    check(
        objects()
            .iter()
            .map(|id| id.name())
            .eq(expected.keys().map(String::as_str)),
    )?;
    check(objects().iter().all(|id| intrinsic(id.name()) == Some(*id)))?;
    for name in [
        "Reflect.OwnKeys",
        "Map.Prototype",
        "Compartment",
        "",
        "Map ",
        "Map\0",
    ] {
        check(intrinsic(name).is_none())?;
    }
    let map = lookup("Map")?;
    let constructor = own(lookup("Map.prototype")?, "constructor").ok_or(FAIL)?;
    check(
        matches!(constructor.property, Property::Data { value: Value::Object(id), .. } if id == map),
    )?;
    check(initial_globals().iter().any(|recipe| {
        recipe.name == "Map" && recipe.value == GlobalValue::Static(Value::Object(map))
    }))
}

// check: INTRINSIC-SHAPE-1, INTRINSIC-AUTHORITY-1, INTRINSIC-LIBRARY-1
#[test]
fn complete_ordered_object_shapes() -> Result<(), &'static str> {
    for (name, expected) in model()? {
        let id = lookup(&name)?;
        let actual = object(id);
        check(actual.prototype.map(Id::name) == expected.prototype.as_deref())?;
        check(actual.call == expected.call && actual.construct == expected.construct)?;
        check(actual.own.len() == expected.own.len())?;
        for (descriptor, (key, property)) in actual.own.iter().zip(expected.own) {
            check(key_label(descriptor.key) == key)?;
            check(expected_property(descriptor)? == property)?;
            if let Some(symbol_name) = key.strip_prefix('@') {
                check(own_symbol(id, symbol(symbol_name).ok_or(FAIL)?) == Some(descriptor))?;
                check(own(id, &format!("Symbol.{symbol_name}")).is_none())?;
                check(own(id, &key).is_none())?;
            } else {
                check(own(id, &key) == Some(descriptor))?;
            }
        }
    }
    check(own(lookup("Uint8Array.prototype")?, "subarray").is_none())?;
    check(own(lookup("Promise")?, "Symbol.species").is_none())?;
    check(own_string(lookup("Promise")?, &[0xd800]).is_none())?;
    check(lookup("InertFunction")? != lookup("InertAsyncFunction")?)
}

fn edges(id: Id) -> Vec<Id> {
    let shape = object(id);
    let mut targets: Vec<Id> = shape.prototype.into_iter().collect();
    for descriptor in shape.own {
        match descriptor.property {
            Property::Data {
                value: Value::Object(target),
                ..
            } => targets.push(target),
            Property::Accessor { get, set } => {
                targets.extend(get);
                targets.extend(set);
            }
            Property::Data { .. } => {}
        }
    }
    targets
}

fn reachable(root: Id) -> HashSet<Id> {
    let mut visited = HashSet::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        if visited.insert(id) {
            pending.extend(edges(id));
        }
    }
    visited
}

// check: INTRINSIC-CLOSED-1, INTRINSIC-LIBRARY-1
#[test]
fn frozen_graph_and_edge_closure() -> Result<(), &'static str> {
    let known: HashSet<Id> = objects().iter().copied().collect();
    for &id in objects() {
        let shape = object(id);
        check(!shape.extensible)?;
        for descriptor in shape.own {
            check(!descriptor.enumerable && !descriptor.configurable)?;
            check(!matches!(
                descriptor.property,
                Property::Data { writable: true, .. }
            ))?;
        }
        check(edges(id).iter().all(|target| known.contains(target)))?;
        let mut path = HashSet::new();
        let mut prototype = Some(id);
        while let Some(current) = prototype {
            check(path.insert(current))?;
            prototype = object(current).prototype;
        }
    }
    let promise = lookup("Promise")?;
    let prototype = lookup("Promise.prototype")?;
    check(reachable(promise).contains(&prototype) && edges(prototype).contains(&promise))?;
    check(
        reachable(lookup("Symbol.prototype")?)
            .contains(&lookup("Symbol.prototype.get description")?),
    )
}

// check: INTRINSIC-SYMBOL-1
#[test]
fn exact_symbol_inventory_and_static_properties() -> Result<(), &'static str> {
    check(
        symbols()
            .iter()
            .map(|id| id.name())
            .eq(SYMBOLS.iter().copied()),
    )?;
    check(symbols().iter().copied().collect::<HashSet<_>>().len() == SYMBOLS.len())?;
    for (name, &id) in SYMBOLS.iter().zip(symbols()) {
        check(symbol(name) == Some(id))?;
        let descriptor = own(lookup("Symbol")?, name).ok_or(FAIL)?;
        check(
            *descriptor
                == OwnProperty {
                    key: Key::String(name),
                    enumerable: false,
                    configurable: false,
                    property: Property::Data {
                        value: Value::Symbol(id),
                        writable: false,
                    },
                },
        )?;
    }
    for name in ["Iterator", "Symbol.iterator", "dispose", "", "iterator\0"] {
        check(symbol(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-GLOBALS-1, INTRINSIC-AUTHORITY-1, INTRINSIC-LIBRARY-1
#[test]
fn exact_ordered_global_recipes_and_protection() -> Result<(), &'static str> {
    check(initial_globals().len() == GLOBALS.len())?;
    for (&name, recipe) in GLOBALS.iter().zip(initial_globals()) {
        let value = match name {
            "globalThis" => GlobalValue::CompartmentGlobal,
            "Compartment" => GlobalValue::CompartmentConstructor,
            "Infinity" => GlobalValue::Static(Value::NumberBits(0x7ff0000000000000)),
            "NaN" => GlobalValue::Static(Value::NumberBits(0x7ff8000000000000)),
            "undefined" => GlobalValue::Static(Value::Undefined),
            other => GlobalValue::Static(Value::Object(lookup(other)?)),
        };
        check(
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
    for name in GLOBALS.iter().copied().chain(["eval", "Function"]) {
        check(is_protected(&name.encode_utf16().collect::<Vec<_>>()))?;
    }
    for name in [
        "Eval",
        "__proto__",
        "map",
        "Map ",
        "InertFunction",
        "InertAsyncFunction",
    ] {
        check(!is_protected(&name.encode_utf16().collect::<Vec<_>>()))?;
    }
    check(!is_protected(&[0xd800]))
}

fn advance(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *state
}

// check: INTRINSIC-SHAPE-1, INTRINSIC-GLOBALS-1
#[test]
fn utf16_queries_match_exact_own_keys_and_protected_names() -> Result<(), &'static str> {
    let expected = model()?;
    let mut state = 0xc0ffee;
    for (name, shape) in expected {
        let id = lookup(&name)?;
        let string_keys: Vec<Vec<u16>> = shape
            .own
            .iter()
            .filter(|(key, _)| !key.starts_with('@'))
            .map(|(key, _)| key.encode_utf16().collect())
            .collect();
        let protected: Vec<Vec<u16>> = GLOBALS
            .iter()
            .copied()
            .chain(["eval", "Function"])
            .map(|name| name.encode_utf16().collect())
            .collect();
        let mut queries = vec![vec![], vec![0xd800], vec![0xdc00], vec![0xd800, 0xdc00]];
        for key in string_keys.iter().chain(&protected) {
            queries.push(key.clone());
            let mut suffix = key.clone();
            suffix.push(0);
            queries.push(suffix);
            let mut perturbed = key.clone();
            let offset = advance(&mut state) as usize % key.len();
            perturbed[offset] = (advance(&mut state) >> 16) as u16;
            queries.push(perturbed);
        }
        for _ in 0..32 {
            let len = (advance(&mut state) >> 27) as usize;
            queries.push(
                (0..len)
                    .map(|_| (advance(&mut state) >> 16) as u16)
                    .collect(),
            );
        }
        for query in queries {
            check(own_string(id, &query).is_some() == string_keys.contains(&query))?;
            check(is_protected(&query) == protected.contains(&query))?;
        }
        for &name in SYMBOLS {
            let label = format!("@{name}");
            let expected = shape.own.iter().any(|(key, _)| key == &label);
            check(own_symbol(id, symbol(name).ok_or(FAIL)?).is_some() == expected)?;
        }
    }
    Ok(())
}
