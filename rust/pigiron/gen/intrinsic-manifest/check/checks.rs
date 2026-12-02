#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest::{
    self as manifest, Dispatch, GlobalValue, Id, Key, Object, OwnProperty, Property, SymbolId,
    Value, v2,
};
use std::collections::{BTreeMap, HashSet};
use std::panic::catch_unwind;

const ASSERTION: &str = "specgraph assertion";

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
    "Iterator",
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
const V2_ONLY: &[&str] = &[
    "Array.prototype.entries",
    "Array.prototype.keys",
    "Array.prototype.values",
    "ArrayIteratorPrototype",
    "ArrayIteratorPrototype.next",
    "Iterator",
    "Iterator.prototype",
    "Iterator.prototype.get [@@toStringTag]",
    "Iterator.prototype.get constructor",
    "Iterator.prototype.set [@@toStringTag]",
    "Iterator.prototype.set constructor",
    "Iterator.prototype[@@iterator]",
    "Promise.all",
    "Promise.reject",
    "Promise.resolve",
];

// Rows extracted from the contract table. The reference model expands method,
// accessor, error-family, and version notation into ordered descriptors.
const ROWS: &str = r#"
Object.prototype | — | constructor=Object, hasOwnProperty/1, isPrototypeOf/1, propertyIsEnumerable/1, toLocaleString/0, toString/0, valueOf/0
Function.prototype fn(0, "") | Object.prototype | arguments and caller accessors (each getter and setter = ThrowTypeError), constructor=InertFunction, apply/2, bind/1, call/1, toString/0, @hasInstance/1
ThrowTypeError | Function.prototype | ThrowTypeError call, Absent construct, length=0, name=""
InertFunction inert(1, "Function") | Function.prototype | prototype=Function.prototype
InertAsyncFunction inert(1, "AsyncFunction") | InertFunction | prototype=AsyncFunction.prototype
AsyncFunction.prototype | Function.prototype | constructor=InertAsyncFunction, @toStringTag="AsyncFunction"
Object ctor(1) | Function.prototype | prototype=Object.prototype, create/2, defineProperty/3, freeze/1, getOwnPropertyDescriptor/2, getPrototypeOf/1, isExtensible/1, isFrozen/1, keys/1, preventExtensions/1, setPrototypeOf/2
Reflect | Object.prototype | ownKeys/1, @toStringTag="Reflect"
Array ctor(1) | Function.prototype | prototype=Array.prototype
Array.prototype | Object.prototype | length=0, constructor=Array, entries/0, join/1, keys/0, map/1, values/0, @iterator=Array.prototype.values
ArrayIteratorPrototype | Iterator.prototype | next/0, @toStringTag="Array Iterator"
Iterator new(0) | Function.prototype | prototype=Iterator.prototype
Iterator.prototype | Object.prototype | get/set constructor, @iterator/0, get/set @toStringTag
Map new(0) | Function.prototype | prototype=Map.prototype
Map.prototype | Object.prototype | constructor=Map, delete/1, get/1, has/1, set/2, get size, @toStringTag="Map"
ArrayBuffer new(1) | Function.prototype | prototype=ArrayBuffer.prototype
ArrayBuffer.prototype | Object.prototype | constructor=ArrayBuffer, get byteLength, @toStringTag="ArrayBuffer"
TypedArray inert(0, "TypedArray") | Function.prototype | prototype=TypedArray.prototype
TypedArray.prototype | Object.prototype | constructor=TypedArray, get buffer, get byteLength, get byteOffset, get length, subarray/2, get @toStringTag
Uint8Array new(3) | TypedArray | prototype=Uint8Array.prototype, BYTES_PER_ELEMENT=1
Uint8Array.prototype | TypedArray.prototype | constructor=Uint8Array, BYTES_PER_ELEMENT=1
Symbol ctor(0), with ThrowTypeError construct | Function.prototype | prototype=Symbol.prototype, for/1, keyFor/1, then all well-known symbol string properties in symbol enumeration order
Symbol.prototype | Object.prototype | constructor=Symbol, get description, toString/0, valueOf/0, @toPrimitive/1, @toStringTag="Symbol"
Promise new(1) | Function.prototype | prototype=Promise.prototype, all/1, reject/1, resolve/1, get @species
Promise.prototype | Object.prototype | constructor=Promise, then/2, @toStringTag="Promise"
String ctor(1) | Function.prototype | prototype=String.prototype
String.prototype | Object.prototype | length=0, constructor=String, toString/0, valueOf/0
Error ctor(1) | Function.prototype | prototype=Error.prototype
Error.prototype | Object.prototype | constructor=Error, message="", name="Error", toString/0
each native Error X ctor(1) | Error | prototype=X.prototype
each native Error X.prototype | Error.prototype | constructor=X, message="", name="X" (substitute X)
AggregateError ctor(2) | Error | prototype=AggregateError.prototype
AggregateError.prototype | Error.prototype | constructor=AggregateError, message="", name="AggregateError"
Compartment.prototype | Object.prototype | evaluate/1, get globalThis
harden fn(1, "harden") | Function.prototype | —
lockdown fn(0, "lockdown") | Function.prototype | —
"#;

#[derive(Clone, Copy)]
enum View {
    V1,
    V2,
}

impl View {
    fn ids(self) -> &'static [Id] {
        match self {
            Self::V1 => manifest::objects(),
            Self::V2 => v2::objects(),
        }
    }

    fn find(self, name: &str) -> Option<Id> {
        match self {
            Self::V1 => manifest::intrinsic(name),
            Self::V2 => v2::intrinsic(name),
        }
    }

    fn id(self, name: &str) -> Result<Id, &'static str> {
        self.find(name).ok_or(ASSERTION)
    }

    fn object(self, id: Id) -> &'static Object {
        match self {
            Self::V1 => manifest::object(id),
            Self::V2 => v2::object(id),
        }
    }

    fn string(self, id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
        match self {
            Self::V1 => manifest::own_string(id, key),
            Self::V2 => v2::own_string(id, key),
        }
    }

    fn symbol(self, name: &str) -> Option<SymbolId> {
        match self {
            Self::V1 => manifest::symbol(name),
            Self::V2 => v2::symbol(name),
        }
    }

    fn own_symbol(self, id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
        match self {
            Self::V1 => manifest::own_symbol(id, key),
            Self::V2 => v2::own_symbol(id, key),
        }
    }
}

#[derive(Debug, PartialEq)]
enum ExpectedValue {
    Number(u64),
    String(String),
    Object(String),
    Symbol(String),
}

#[derive(Debug, PartialEq)]
enum ExpectedProperty {
    Data(ExpectedValue),
    Accessor(String, Option<String>),
}

#[derive(Debug, PartialEq)]
struct Shape {
    prototype: Option<String>,
    call: Dispatch,
    construct: Dispatch,
    own: Vec<(String, ExpectedProperty)>,
}

impl Shape {
    fn with_metadata(mut self, length: &str, name: &str) -> Self {
        let length = length
            .parse::<f64>()
            .expect("numeric length in contract rows");
        self.own.push((
            "length".into(),
            ExpectedProperty::Data(ExpectedValue::Number(length.to_bits())),
        ));
        self.own.push((
            "name".into(),
            ExpectedProperty::Data(ExpectedValue::String(name.into())),
        ));
        self
    }

    fn native(length: &str, name: &str) -> Self {
        Self {
            prototype: Some("Function.prototype".into()),
            call: Dispatch::Native,
            construct: Dispatch::Absent,
            own: Vec::new(),
        }
        .with_metadata(length, name)
    }
}

fn accessor_name(key: &str) -> (String, String) {
    if let Some(symbol) = key.strip_prefix('@') {
        (format!("[@@{symbol}]"), format!("[Symbol.{symbol}]"))
    } else {
        (key.into(), key.into())
    }
}

fn model(view: View) -> BTreeMap<String, Shape> {
    use Dispatch::{Absent, Native, ThrowTypeError};

    let mut result = BTreeMap::new();
    for row in ROWS.lines().filter(|row| !row.is_empty()) {
        let columns: Vec<_> = row.split(" | ").collect();
        let names: &[&str] = if row.starts_with("each native Error") {
            &[
                "EvalError",
                "RangeError",
                "ReferenceError",
                "SyntaxError",
                "TypeError",
                "URIError",
            ]
        } else {
            &["X"]
        };
        for native_error in names {
            let policy = columns[0]
                .trim_start_matches("each native Error ")
                .replace('X', native_error);
            let (owner, policy) = policy.split_once(' ').unwrap_or((&policy, ""));
            if matches!(view, View::V1) && V2_ONLY.contains(&owner) {
                continue;
            }
            let mut shape = Shape {
                prototype: (columns[1] != "—").then(|| columns[1].to_owned()),
                call: Absent,
                construct: Absent,
                own: Vec::new(),
            };
            if let Some((kind, arguments)) = policy.split_once('(') {
                let (arguments, suffix) = arguments
                    .split_once(')')
                    .expect("policy arguments in contract rows");
                let (length, name) = arguments
                    .split_once(", ")
                    .map_or((arguments, owner), |(length, name)| {
                        (length, name.trim_matches('"'))
                    });
                (shape.call, shape.construct) = match (kind, suffix) {
                    ("ctor", ", with ThrowTypeError construct") => (Native, ThrowTypeError),
                    ("ctor", "") => (Native, Native),
                    ("new", "") => (ThrowTypeError, Native),
                    ("fn", "") => (Native, Absent),
                    ("inert", "") => (ThrowTypeError, ThrowTypeError),
                    _ => panic!("unknown dispatch in contract rows"),
                };
                shape = shape.with_metadata(length, name);
            }
            for descriptor in columns[2].split(", ") {
                let descriptor = descriptor
                    .trim_end_matches(" (substitute X)")
                    .replace('X', native_error);
                let descriptor = descriptor.as_str();
                if matches!(view, View::V1)
                    && match owner {
                        "Array.prototype" => matches!(
                            descriptor,
                            "entries/0"
                                | "keys/0"
                                | "values/0"
                                | "@iterator=Array.prototype.values"
                        ),
                        "Promise" => matches!(descriptor, "all/1" | "reject/1" | "resolve/1"),
                        _ => false,
                    }
                {
                    continue;
                }
                if descriptor == "—" {
                    continue;
                }
                if descriptor == "ThrowTypeError call" {
                    shape.call = ThrowTypeError;
                    continue;
                }
                if descriptor == "Absent construct" {
                    shape.construct = Absent;
                    continue;
                }
                if descriptor
                    == "arguments and caller accessors (each getter and setter = ThrowTypeError)"
                {
                    for key in ["arguments", "caller"] {
                        shape.own.push((
                            key.into(),
                            ExpectedProperty::Accessor(
                                "ThrowTypeError".into(),
                                Some("ThrowTypeError".into()),
                            ),
                        ));
                    }
                    continue;
                }
                if let Some((key, value)) = descriptor.split_once('=') {
                    let value = if value.starts_with('"') {
                        ExpectedValue::String(value.trim_matches('"').into())
                    } else if let Ok(number) = value.parse::<f64>() {
                        ExpectedValue::Number(number.to_bits())
                    } else {
                        ExpectedValue::Object(value.into())
                    };
                    shape.own.push((key.into(), ExpectedProperty::Data(value)));
                    continue;
                }
                if let Some(key) = descriptor
                    .strip_prefix("get/set ")
                    .or_else(|| descriptor.strip_prefix("get "))
                {
                    let (key_id, key_name) = accessor_name(key);
                    let getter = format!("{owner}.get {key_id}");
                    assert!(
                        result
                            .insert(
                                getter.clone(),
                                Shape::native("0", &format!("get {key_name}"))
                            )
                            .is_none()
                    );
                    let setter = descriptor.starts_with("get/set ").then(|| {
                        let setter = format!("{owner}.set {key_id}");
                        assert!(
                            result
                                .insert(
                                    setter.clone(),
                                    Shape::native("1", &format!("set {key_name}"))
                                )
                                .is_none()
                        );
                        setter
                    });
                    shape
                        .own
                        .push((key.into(), ExpectedProperty::Accessor(getter, setter)));
                    continue;
                }
                if let Some((key, length)) = descriptor.split_once('/') {
                    let (key_id, name) = accessor_name(key);
                    let id = if key.starts_with('@') {
                        format!("{owner}{key_id}")
                    } else {
                        format!("{owner}.{key_id}")
                    };
                    assert!(
                        result
                            .insert(id.clone(), Shape::native(length, &name))
                            .is_none()
                    );
                    shape.own.push((
                        key.into(),
                        ExpectedProperty::Data(ExpectedValue::Object(id)),
                    ));
                    continue;
                }
                match descriptor {
                    "then all well-known symbol string properties in symbol enumeration order" => {
                        shape.own.extend(SYMBOLS.iter().map(|symbol| {
                            (
                                (*symbol).into(),
                                ExpectedProperty::Data(ExpectedValue::Symbol((*symbol).into())),
                            )
                        }));
                    }
                    _ => panic!("unknown descriptor in contract rows: {descriptor}"),
                }
            }
            assert!(result.insert(owner.into(), shape).is_none());
        }
    }
    result
}

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(ASSERTION)
}

fn check_ids(view: View) -> Result<(), &'static str> {
    let expected = model(view);
    let actual: Vec<_> = view.ids().iter().map(|id| id.name()).collect();
    require(actual == expected.keys().map(String::as_str).collect::<Vec<_>>())?;
    for id in view.ids() {
        require(view.find(id.name()) == Some(*id))?;
        for invalid in [
            format!(" {}", id.name()),
            format!("{}\0", id.name()),
            id.name().to_ascii_uppercase(),
        ] {
            if !expected.contains_key(&invalid) {
                require(view.find(&invalid).is_none())?;
            }
        }
    }
    for absent in [
        "Reflect.OwnKeys",
        "Map.Prototype",
        "Compartment",
        "Array.prototype[@@iterator]",
        "Iterator.from",
        "Iterator.prototype.map",
        "Promise.race",
        "String.prototype[@@iterator]",
        "TypedArray.prototype[@@iterator]",
        "Map.prototype.entries",
    ] {
        require(view.find(absent).is_none())?;
    }
    Ok(())
}

fn expected_descriptor(
    view: View,
    expectation: &ExpectedProperty,
) -> Result<Property, &'static str> {
    Ok(match expectation {
        ExpectedProperty::Data(value) => Property::Data {
            writable: false,
            value: match value {
                ExpectedValue::Number(number) => Value::NumberBits(*number),
                ExpectedValue::String(_) => {
                    return Err("unexpected string value in descriptor oracle");
                }
                ExpectedValue::Object(name) => Value::Object(view.id(name)?),
                ExpectedValue::Symbol(name) => Value::Symbol(view.symbol(name).ok_or(ASSERTION)?),
            },
        },
        ExpectedProperty::Accessor(get, set) => Property::Accessor {
            get: Some(view.id(get)?),
            set: set.as_deref().map(|name| view.id(name)).transpose()?,
        },
    })
}

fn check_shape(view: View) -> Result<(), &'static str> {
    for (name, shape) in model(view) {
        let id = view.id(&name)?;
        let actual = view.object(id);
        require(
            actual.prototype
                == shape
                    .prototype
                    .as_deref()
                    .map(|name| view.id(name))
                    .transpose()?,
        )?;
        require((actual.call, actual.construct) == (shape.call, shape.construct))?;
        require(actual.own.len() == shape.own.len())?;
        for (own, (key, property)) in actual.own.iter().zip(&shape.own) {
            require(!own.enumerable && !own.configurable)?;
            if let Some(symbol_name) = key.strip_prefix('@') {
                let symbol = view.symbol(symbol_name).ok_or(ASSERTION)?;
                require(own.key == Key::Symbol(symbol))?;
                require(view.own_symbol(id, symbol) == Some(own))?;
                require(
                    view.string(
                        id,
                        &format!("Symbol.{symbol_name}")
                            .encode_utf16()
                            .collect::<Vec<_>>(),
                    )
                    .is_none(),
                )?;
            } else {
                require(matches!(own.key, Key::String(actual) if actual == key))?;
                require(view.string(id, &key.encode_utf16().collect::<Vec<_>>()) == Some(own))?;
            }
            match property {
                ExpectedProperty::Data(ExpectedValue::String(text)) => require(
                    matches!(own.property, Property::Data { value: Value::String(actual), writable: false } if actual == text),
                )?,
                _ => require(own.property == expected_descriptor(view, property)?)?,
            }
        }
    }
    Ok(())
}

fn object_edges(object: &Object) -> impl Iterator<Item = Id> + '_ {
    object
        .prototype
        .into_iter()
        .chain(object.own.iter().flat_map(|descriptor| {
            match descriptor.property {
                Property::Data {
                    value: Value::Object(id),
                    ..
                } => [Some(id), None],
                Property::Accessor { get, set } => [get, set],
                _ => [None, None],
            }
            .into_iter()
            .flatten()
        }))
}

fn reachable(view: View, from: Id) -> HashSet<Id> {
    let mut visited = HashSet::new();
    let mut pending = vec![from];
    while let Some(id) = pending.pop() {
        if visited.insert(id) {
            pending.extend(object_edges(view.object(id)));
        }
    }
    visited
}

fn check_closed(view: View) -> Result<(), &'static str> {
    let ids: HashSet<_> = view.ids().iter().copied().collect();
    for &id in view.ids() {
        let actual = view.object(id);
        require(!actual.extensible)?;
        require(actual.own.iter().all(|own| {
            !own.configurable && !matches!(own.property, Property::Data { writable: true, .. })
        }))?;
        require(object_edges(actual).all(|edge| ids.contains(&edge)))?;

        let mut cursor = Some(id);
        let mut seen = HashSet::new();
        while let Some(ancestor) = cursor {
            require(ids.contains(&ancestor) && seen.insert(ancestor))?;
            cursor = view.object(ancestor).prototype;
        }
    }

    let promise = view.id("Promise")?;
    let promise_prototype = view.id("Promise.prototype")?;
    require(reachable(view, promise).contains(&promise_prototype))?;
    require(reachable(view, promise_prototype).contains(&promise))?;
    require(
        reachable(view, view.id("Symbol.prototype")?)
            .contains(&view.id("Symbol.prototype.get description")?),
    )?;
    Ok(())
}

// check: INTRINSIC-ID-1
#[test]
fn v1_identity_inventory_and_spellings_are_exact() -> Result<(), &'static str> {
    require(manifest::PROFILE == "locked-realm-bootstrap-v1")?;
    check_ids(View::V1)
}

// check: INTRINSIC-ID-1
#[test]
fn v2_identity_inventory_and_spellings_are_exact() -> Result<(), &'static str> {
    require(v2::PROFILE == "locked-realm-bootstrap-v2")?;
    check_ids(View::V2)
}

// check: INTRINSIC-ID-1
#[test]
fn shared_ids_match_and_only_v2_admits_new_ids() -> Result<(), &'static str> {
    let old_ids: HashSet<_> = manifest::objects().iter().copied().collect();
    let new_ids: HashSet<_> = v2::objects().iter().copied().collect();
    require(old_ids.is_subset(&new_ids))?;
    for id in old_ids.iter().copied() {
        require(v2::intrinsic(id.name()) == Some(id))?;
    }
    let mut added: Vec<_> = new_ids.difference(&old_ids).map(|id| id.name()).collect();
    added.sort_unstable();
    require(added == V2_ONLY)?;
    for &name in V2_ONLY {
        require(manifest::intrinsic(name).is_none() && v2::intrinsic(name).is_some())?;
    }
    Ok(())
}

// check: INTRINSIC-SHAPE-1
#[test]
fn v1_panics_when_new_id_is_used_for_metadata_or_own_lookup() -> Result<(), &'static str> {
    let iterator_symbol = v2::symbol("iterator").ok_or(ASSERTION)?;
    for &name in V2_ONLY {
        let id = View::V2.id(name)?;
        require(catch_unwind(|| manifest::object(id)).is_err())?;
        require(catch_unwind(|| manifest::own_string(id, &[])).is_err())?;
        require(catch_unwind(|| manifest::own_symbol(id, iterator_symbol)).is_err())?;
    }
    Ok(())
}

// check: INTRINSIC-SHAPE-1, INTRINSIC-LIBRARY-1, INTRINSIC-AUTHORITY-1
#[test]
fn v1_has_exact_ordered_shapes_dispatch_and_authority_metadata() -> Result<(), &'static str> {
    check_shape(View::V1)
}

// check: INTRINSIC-SHAPE-1, INTRINSIC-LIBRARY-1, INTRINSIC-AUTHORITY-1
#[test]
fn v2_has_exact_ordered_shapes_dispatch_and_authority_metadata() -> Result<(), &'static str> {
    check_shape(View::V2)
}

// check: INTRINSIC-CLOSED-1
#[test]
fn v1_is_frozen_and_all_edges_stay_inside_its_graph() -> Result<(), &'static str> {
    check_closed(View::V1)
}

// check: INTRINSIC-CLOSED-1
#[test]
fn v2_is_frozen_and_all_edges_stay_inside_its_graph() -> Result<(), &'static str> {
    check_closed(View::V2)
}

fn check_globals(view: View) -> Result<(), &'static str> {
    let (globals, protected): (_, fn(&[u16]) -> bool) = match view {
        View::V1 => (manifest::initial_globals(), manifest::is_protected),
        View::V2 => (v2::initial_globals(), v2::is_protected),
    };
    let names: Vec<_> = GLOBALS
        .iter()
        .copied()
        .filter(|name| matches!(view, View::V2) || *name != "Iterator")
        .collect();
    require(
        globals
            .iter()
            .map(|global| global.name)
            .eq(names.iter().copied()),
    )?;

    for global in globals {
        let value = match global.name {
            "globalThis" => GlobalValue::CompartmentGlobal,
            "Compartment" => GlobalValue::CompartmentConstructor,
            "Infinity" => GlobalValue::Static(Value::NumberBits(0x7ff0000000000000)),
            "NaN" => GlobalValue::Static(Value::NumberBits(0x7ff8000000000000)),
            "undefined" => GlobalValue::Static(Value::Undefined),
            name => GlobalValue::Static(Value::Object(view.id(name)?)),
        };
        require(global.value == value)?;
        require(!global.writable && !global.enumerable && !global.configurable)?;
    }

    for name in names.iter().copied().chain(["eval", "Function"]) {
        let key: Vec<_> = name.encode_utf16().collect();
        require(protected(&key))?;
        for suffix in [0, 0x20, 0xd800, 0xdfff] {
            let mut malformed = key.clone();
            malformed.push(suffix);
            require(!protected(&malformed))?;
        }
    }
    for absent in [
        "Eval",
        "__proto__",
        "map",
        "Map ",
        "iterator",
        "InertFunction",
        "InertAsyncFunction",
    ] {
        require(!protected(&absent.encode_utf16().collect::<Vec<_>>()))?;
    }
    require(!protected(&[0xD800]))?;
    require(protected(&"Iterator".encode_utf16().collect::<Vec<_>>()) == matches!(view, View::V2))
}

// check: INTRINSIC-GLOBALS-1, INTRINSIC-AUTHORITY-1
#[test]
fn initial_global_recipes_and_protection_are_versioned() -> Result<(), &'static str> {
    check_globals(View::V1)?;
    check_globals(View::V2)
}

// check: INTRINSIC-SYMBOL-1
#[test]
fn well_known_symbols_are_ordered_exact_and_shared() -> Result<(), &'static str> {
    for (view, ids) in [(View::V1, manifest::symbols()), (View::V2, v2::symbols())] {
        require(ids.iter().map(|id| id.name()).eq(SYMBOLS.iter().copied()))?;
        let symbol_constructor = view.id("Symbol")?;
        for &id in ids {
            require(view.symbol(id.name()) == Some(id))?;
            let key: Vec<_> = id.name().encode_utf16().collect();
            require(
                view.string(symbol_constructor, &key)
                    == Some(&OwnProperty {
                        key: Key::String(id.name()),
                        enumerable: false,
                        configurable: false,
                        property: Property::Data {
                            value: Value::Symbol(id),
                            writable: false,
                        },
                    }),
            )?;
        }
        for absent in [
            "Iterator",
            "Symbol.iterator",
            "dispose",
            "iterator\0",
            "toStringTag ",
        ] {
            require(view.symbol(absent).is_none())?;
        }
    }
    require(manifest::symbols() == v2::symbols())?;
    let symbols: HashSet<_> = manifest::symbols().iter().copied().collect();
    require(symbols.len() == SYMBOLS.len() && v2::symbols().iter().all(|id| symbols.contains(id)))
}

fn check_lookup(view: View) -> Result<(), &'static str> {
    let mut state = 0x8c511811u32;
    for &id in view.ids() {
        let strings: Vec<_> = view
            .object(id)
            .own
            .iter()
            .filter_map(|own| match own.key {
                Key::String(key) => Some((key.encode_utf16().collect::<Vec<_>>(), own)),
                Key::Symbol(_) => None,
            })
            .collect();
        for (key, _) in &strings {
            for unit in [0, 0x20, 0x0100, 0xd800, 0xdc00, 0xfffd] {
                for position in 0..=key.len() {
                    let mut query = key.clone();
                    query.insert(position, unit);
                    let expected = strings
                        .iter()
                        .find(|(key, _)| *key == query)
                        .map(|(_, own)| *own);
                    require(view.string(id, &query) == expected)?;
                }
            }
        }
        for sample in 0..32 {
            let mut query = strings
                .get(sample % strings.len().max(1))
                .map_or_else(Vec::new, |(key, _)| key.clone());
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            query.insert(state as usize % (query.len() + 1), (state >> 16) as u16);
            let expected = strings
                .iter()
                .find(|(key, _)| *key == query)
                .map(|(_, own)| *own);
            require(view.string(id, &query) == expected)?;
        }
        for query in [&[][..], &[0xd800], &[0xdc00], &[0xd800, 0xdc00]] {
            require(view.string(id, query).is_none())?;
        }
        for name in SYMBOLS {
            let symbol = view.symbol(name).ok_or(ASSERTION)?;
            let expected = view
                .object(id)
                .own
                .iter()
                .find(|own| own.key == Key::Symbol(symbol));
            require(view.own_symbol(id, symbol) == expected)?;
        }
    }
    for (child, own_only) in [
        ("Uint8Array.prototype", "subarray"),
        ("Compartment.prototype", "constructor"),
        ("Promise", "Symbol.species"),
        ("Function.prototype", "Symbol.hasInstance"),
    ] {
        require(
            view.string(
                view.id(child)?,
                &own_only.encode_utf16().collect::<Vec<_>>(),
            )
            .is_none(),
        )?;
    }
    Ok(())
}

// check: INTRINSIC-SHAPE-1
#[test]
fn own_lookups_compare_exact_utf16_and_separate_symbol_keys() -> Result<(), &'static str> {
    check_lookup(View::V1)?;
    check_lookup(View::V2)
}

// check: INTRINSIC-SHAPE-1, INTRINSIC-LIBRARY-1
#[test]
fn array_and_promise_own_lookup_follow_the_selected_view() -> Result<(), &'static str> {
    let view = View::V2;
    let array = view.id("Array.prototype")?;
    let iterator = view.symbol("iterator").ok_or(ASSERTION)?;
    require(manifest::own_symbol(array, iterator).is_none())?;
    let values = view.id("Array.prototype.values")?;
    let alias = Property::Data {
        value: Value::Object(values),
        writable: false,
    };
    require(v2::own_symbol(array, iterator).map(|own| own.property) == Some(alias))?;
    require(
        v2::own_string(array, &"values".encode_utf16().collect::<Vec<_>>()).map(|own| own.property)
            == Some(alias),
    )?;

    let shared = view.id("Iterator.prototype")?;
    let identity = view.id("Iterator.prototype[@@iterator]")?;
    require(identity != values)?;
    require(
        v2::own_symbol(shared, iterator).map(|own| own.property)
            == Some(Property::Data {
                value: Value::Object(identity),
                writable: false,
            }),
    )?;
    let array_iterator = view.id("ArrayIteratorPrototype")?;
    require(v2::object(array_iterator).prototype == Some(shared))?;
    require(v2::own_symbol(array_iterator, iterator).is_none())?;

    let promise = view.id("Promise")?;
    for (id, names) in [
        (array, &["entries", "keys", "values"][..]),
        (promise, &["all", "reject", "resolve"][..]),
    ] {
        for name in names {
            let key: Vec<_> = name.encode_utf16().collect();
            require(manifest::own_string(id, &key).is_none())?;
            require(v2::own_string(id, &key).is_some())?;
        }
    }
    let species = view.symbol("species").ok_or(ASSERTION)?;
    require(manifest::own_symbol(promise, species) == v2::own_symbol(promise, species))?;
    Ok(())
}
