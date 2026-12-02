#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(&'static str);

impl Id {
    pub fn name(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SymbolId(&'static str);

impl SymbolId {
    pub fn name(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    String(&'static str),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Dispatch {
    Absent,
    Native,
    ThrowTypeError,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

use Dispatch::{Absent, Native, ThrowTypeError};
use Key::{String as StrKey, Symbol as SymKey};
use Value::{NumberBits, String as StrValue};

const fn reference(name: &'static str) -> Value {
    Value::Object(Id(name))
}

const fn sym(name: &'static str) -> Key {
    SymKey(SymbolId(name))
}

const fn number(value: f64) -> Value {
    NumberBits(value.to_bits())
}

// req: INTRINSIC-SHAPE-1, INTRINSIC-CLOSED-1
const fn data(key: Key, value: Value) -> OwnProperty {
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

const fn field(name: &'static str, value: Value) -> OwnProperty {
    data(StrKey(name), value)
}

const fn accessor(key: Key, get: &'static str, set: Option<Id>) -> OwnProperty {
    OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Accessor {
            get: Some(Id(get)),
            set,
        },
    }
}

const fn shape(
    prototype: Option<Id>,
    call: Dispatch,
    construct: Dispatch,
    own: &'static [OwnProperty],
) -> Object {
    Object {
        prototype,
        call,
        construct,
        extensible: false,
        own,
    }
}

macro_rules! object_shape {
    ($proto:expr, $call:ident, $construct:ident; $($own:expr),* $(,)?) => {
        shape($proto, $call, $construct, &[$($own),*])
    };
    ($proto:expr, $call:ident, $construct:ident; $length:literal, $name:literal; $($own:expr),* $(,)?) => {
        shape($proto, $call, $construct, &[
            field("length", number($length as f64)),
            field("name", StrValue($name)),
            $($own),*
        ])
    };
}

macro_rules! native {
    ($length:literal, $name:literal) => {
        object_shape!(FUNCTION, Native, Absent; $length, $name;)
    };
}

struct Entry {
    v1: Option<Object>,
    v2: Object,
}

macro_rules! versions {
    (both $shape:expr) => {
        Entry {
            v1: Some($shape),
            v2: $shape,
        }
    };
    (split $v1:expr, $v2:expr) => {
        Entry {
            v1: Some($v1),
            v2: $v2,
        }
    };
    (later $shape:expr) => {
        Entry {
            v1: None,
            v2: $shape,
        }
    };
}

macro_rules! graph {
    ($($name:literal => $mode:ident($($shape:expr),+)),* $(,)?) => {
        static IDS: &[Id] = &[$(Id($name)),*];
        static ENTRIES: &[Entry] = &[$(versions!($mode $($shape),+)),*];
    };
}

const FUNCTION: Option<Id> = Some(Id("Function.prototype"));
const OBJECT: Option<Id> = Some(Id("Object.prototype"));
const ERROR: Option<Id> = Some(Id("Error"));
const ERROR_PROTOTYPE: Option<Id> = Some(Id("Error.prototype"));

// req: INTRINSIC-ID-1, INTRINSIC-SHAPE-1, INTRINSIC-CLOSED-1, INTRINSIC-LIBRARY-1
graph! {
    "AggregateError" => both(object_shape!(ERROR, Native, Native; 2, "AggregateError";
        field("prototype", reference("AggregateError.prototype")),
    )),
    "AggregateError.prototype" => both(object_shape!(ERROR_PROTOTYPE, Absent, Absent;
        field("constructor", reference("AggregateError")),
        field("message", StrValue("")),
        field("name", StrValue("AggregateError")),
    )),
    "Array" => both(object_shape!(FUNCTION, Native, Native; 1, "Array";
        field("prototype", reference("Array.prototype")),
    )),
    "Array.prototype" => split(
        object_shape!(OBJECT, Absent, Absent;
            field("length", number(0.0)),
            field("constructor", reference("Array")),
            field("join", reference("Array.prototype.join")),
            field("map", reference("Array.prototype.map")),
        ),
        object_shape!(OBJECT, Absent, Absent;
            field("length", number(0.0)),
            field("constructor", reference("Array")),
            field("entries", reference("Array.prototype.entries")),
            field("join", reference("Array.prototype.join")),
            field("keys", reference("Array.prototype.keys")),
            field("map", reference("Array.prototype.map")),
            field("values", reference("Array.prototype.values")),
            data(sym("iterator"), reference("Array.prototype.values")),
        )
    ),
    "Array.prototype.entries" => later(native!(0, "entries")),
    "Array.prototype.join" => both(native!(1, "join")),
    "Array.prototype.keys" => later(native!(0, "keys")),
    "Array.prototype.map" => both(native!(1, "map")),
    "Array.prototype.values" => later(native!(0, "values")),
    "ArrayBuffer" => both(object_shape!(FUNCTION, ThrowTypeError, Native; 1, "ArrayBuffer";
        field("prototype", reference("ArrayBuffer.prototype")),
    )),
    "ArrayBuffer.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("constructor", reference("ArrayBuffer")),
        accessor(StrKey("byteLength"), "ArrayBuffer.prototype.get byteLength", None),
        data(sym("toStringTag"), StrValue("ArrayBuffer")),
    )),
    "ArrayBuffer.prototype.get byteLength" => both(native!(0, "get byteLength")),
    "ArrayIteratorPrototype" => later(object_shape!(Some(Id("Iterator.prototype")), Absent, Absent;
        field("next", reference("ArrayIteratorPrototype.next")),
        data(sym("toStringTag"), StrValue("Array Iterator")),
    )),
    "ArrayIteratorPrototype.next" => later(native!(0, "next")),
    "AsyncFunction.prototype" => both(object_shape!(FUNCTION, Absent, Absent;
        field("constructor", reference("InertAsyncFunction")),
        data(sym("toStringTag"), StrValue("AsyncFunction")),
    )),
    // req: INTRINSIC-AUTHORITY-1
    "Compartment.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("evaluate", reference("Compartment.prototype.evaluate")),
        accessor(StrKey("globalThis"), "Compartment.prototype.get globalThis", None),
    )),
    "Compartment.prototype.evaluate" => both(native!(1, "evaluate")),
    "Compartment.prototype.get globalThis" => both(native!(0, "get globalThis")),
    "Error" => both(object_shape!(FUNCTION, Native, Native; 1, "Error";
        field("prototype", reference("Error.prototype")),
    )),
    "Error.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("constructor", reference("Error")),
        field("message", StrValue("")),
        field("name", StrValue("Error")),
        field("toString", reference("Error.prototype.toString")),
    )),
    "Error.prototype.toString" => both(native!(0, "toString")),
    "EvalError" => both(object_shape!(ERROR, Native, Native; 1, "EvalError";
        field("prototype", reference("EvalError.prototype")),
    )),
    "EvalError.prototype" => both(object_shape!(ERROR_PROTOTYPE, Absent, Absent;
        field("constructor", reference("EvalError")),
        field("message", StrValue("")),
        field("name", StrValue("EvalError")),
    )),
    "Function.prototype" => both(object_shape!(OBJECT, Native, Absent; 0, "";
        accessor(StrKey("arguments"), "ThrowTypeError", Some(Id("ThrowTypeError"))),
        accessor(StrKey("caller"), "ThrowTypeError", Some(Id("ThrowTypeError"))),
        field("constructor", reference("InertFunction")),
        field("apply", reference("Function.prototype.apply")),
        field("bind", reference("Function.prototype.bind")),
        field("call", reference("Function.prototype.call")),
        field("toString", reference("Function.prototype.toString")),
        data(sym("hasInstance"), reference("Function.prototype[@@hasInstance]")),
    )),
    "Function.prototype.apply" => both(native!(2, "apply")),
    "Function.prototype.bind" => both(native!(1, "bind")),
    "Function.prototype.call" => both(native!(1, "call")),
    "Function.prototype.toString" => both(native!(0, "toString")),
    "Function.prototype[@@hasInstance]" => both(native!(1, "[Symbol.hasInstance]")),
    // req: INTRINSIC-AUTHORITY-1
    "InertAsyncFunction" => both(object_shape!(Some(Id("InertFunction")), ThrowTypeError, ThrowTypeError; 1, "AsyncFunction";
        field("prototype", reference("AsyncFunction.prototype")),
    )),
    // req: INTRINSIC-AUTHORITY-1
    "InertFunction" => both(object_shape!(FUNCTION, ThrowTypeError, ThrowTypeError; 1, "Function";
        field("prototype", reference("Function.prototype")),
    )),
    "Iterator" => later(object_shape!(FUNCTION, ThrowTypeError, Native; 0, "Iterator";
        field("prototype", reference("Iterator.prototype")),
    )),
    "Iterator.prototype" => later(object_shape!(OBJECT, Absent, Absent;
        accessor(StrKey("constructor"), "Iterator.prototype.get constructor", Some(Id("Iterator.prototype.set constructor"))),
        data(sym("iterator"), reference("Iterator.prototype[@@iterator]")),
        accessor(sym("toStringTag"), "Iterator.prototype.get [@@toStringTag]", Some(Id("Iterator.prototype.set [@@toStringTag]"))),
    )),
    "Iterator.prototype.get [@@toStringTag]" => later(native!(0, "get [Symbol.toStringTag]")),
    "Iterator.prototype.get constructor" => later(native!(0, "get constructor")),
    "Iterator.prototype.set [@@toStringTag]" => later(native!(1, "set [Symbol.toStringTag]")),
    "Iterator.prototype.set constructor" => later(native!(1, "set constructor")),
    "Iterator.prototype[@@iterator]" => later(native!(0, "[Symbol.iterator]")),
    "Map" => both(object_shape!(FUNCTION, ThrowTypeError, Native; 0, "Map";
        field("prototype", reference("Map.prototype")),
    )),
    "Map.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("constructor", reference("Map")),
        field("delete", reference("Map.prototype.delete")),
        field("get", reference("Map.prototype.get")),
        field("has", reference("Map.prototype.has")),
        field("set", reference("Map.prototype.set")),
        accessor(StrKey("size"), "Map.prototype.get size", None),
        data(sym("toStringTag"), StrValue("Map")),
    )),
    "Map.prototype.delete" => both(native!(1, "delete")),
    "Map.prototype.get" => both(native!(1, "get")),
    "Map.prototype.get size" => both(native!(0, "get size")),
    "Map.prototype.has" => both(native!(1, "has")),
    "Map.prototype.set" => both(native!(2, "set")),
    "Object" => both(object_shape!(FUNCTION, Native, Native; 1, "Object";
        field("prototype", reference("Object.prototype")),
        field("create", reference("Object.create")),
        field("defineProperty", reference("Object.defineProperty")),
        field("freeze", reference("Object.freeze")),
        field("getOwnPropertyDescriptor", reference("Object.getOwnPropertyDescriptor")),
        field("getPrototypeOf", reference("Object.getPrototypeOf")),
        field("isExtensible", reference("Object.isExtensible")),
        field("isFrozen", reference("Object.isFrozen")),
        field("keys", reference("Object.keys")),
        field("preventExtensions", reference("Object.preventExtensions")),
        field("setPrototypeOf", reference("Object.setPrototypeOf")),
    )),
    "Object.create" => both(native!(2, "create")),
    "Object.defineProperty" => both(native!(3, "defineProperty")),
    "Object.freeze" => both(native!(1, "freeze")),
    "Object.getOwnPropertyDescriptor" => both(native!(2, "getOwnPropertyDescriptor")),
    "Object.getPrototypeOf" => both(native!(1, "getPrototypeOf")),
    "Object.isExtensible" => both(native!(1, "isExtensible")),
    "Object.isFrozen" => both(native!(1, "isFrozen")),
    "Object.keys" => both(native!(1, "keys")),
    "Object.preventExtensions" => both(native!(1, "preventExtensions")),
    "Object.prototype" => both(object_shape!(None, Absent, Absent;
        field("constructor", reference("Object")),
        field("hasOwnProperty", reference("Object.prototype.hasOwnProperty")),
        field("isPrototypeOf", reference("Object.prototype.isPrototypeOf")),
        field("propertyIsEnumerable", reference("Object.prototype.propertyIsEnumerable")),
        field("toLocaleString", reference("Object.prototype.toLocaleString")),
        field("toString", reference("Object.prototype.toString")),
        field("valueOf", reference("Object.prototype.valueOf")),
    )),
    "Object.prototype.hasOwnProperty" => both(native!(1, "hasOwnProperty")),
    "Object.prototype.isPrototypeOf" => both(native!(1, "isPrototypeOf")),
    "Object.prototype.propertyIsEnumerable" => both(native!(1, "propertyIsEnumerable")),
    "Object.prototype.toLocaleString" => both(native!(0, "toLocaleString")),
    "Object.prototype.toString" => both(native!(0, "toString")),
    "Object.prototype.valueOf" => both(native!(0, "valueOf")),
    "Object.setPrototypeOf" => both(native!(2, "setPrototypeOf")),
    "Promise" => split(
        object_shape!(FUNCTION, ThrowTypeError, Native; 1, "Promise";
            field("prototype", reference("Promise.prototype")),
            accessor(sym("species"), "Promise.get [@@species]", None),
        ),
        object_shape!(FUNCTION, ThrowTypeError, Native; 1, "Promise";
            field("prototype", reference("Promise.prototype")),
            field("all", reference("Promise.all")),
            field("reject", reference("Promise.reject")),
            field("resolve", reference("Promise.resolve")),
            accessor(sym("species"), "Promise.get [@@species]", None),
        )
    ),
    "Promise.all" => later(native!(1, "all")),
    "Promise.get [@@species]" => both(native!(0, "get [Symbol.species]")),
    "Promise.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("constructor", reference("Promise")),
        field("then", reference("Promise.prototype.then")),
        data(sym("toStringTag"), StrValue("Promise")),
    )),
    "Promise.prototype.then" => both(native!(2, "then")),
    "Promise.reject" => later(native!(1, "reject")),
    "Promise.resolve" => later(native!(1, "resolve")),
    "RangeError" => both(object_shape!(ERROR, Native, Native; 1, "RangeError";
        field("prototype", reference("RangeError.prototype")),
    )),
    "RangeError.prototype" => both(object_shape!(ERROR_PROTOTYPE, Absent, Absent;
        field("constructor", reference("RangeError")),
        field("message", StrValue("")),
        field("name", StrValue("RangeError")),
    )),
    "ReferenceError" => both(object_shape!(ERROR, Native, Native; 1, "ReferenceError";
        field("prototype", reference("ReferenceError.prototype")),
    )),
    "ReferenceError.prototype" => both(object_shape!(ERROR_PROTOTYPE, Absent, Absent;
        field("constructor", reference("ReferenceError")),
        field("message", StrValue("")),
        field("name", StrValue("ReferenceError")),
    )),
    "Reflect" => both(object_shape!(OBJECT, Absent, Absent;
        field("ownKeys", reference("Reflect.ownKeys")),
        data(sym("toStringTag"), StrValue("Reflect")),
    )),
    "Reflect.ownKeys" => both(native!(1, "ownKeys")),
    "String" => both(object_shape!(FUNCTION, Native, Native; 1, "String";
        field("prototype", reference("String.prototype")),
    )),
    "String.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("length", number(0.0)),
        field("constructor", reference("String")),
        field("toString", reference("String.prototype.toString")),
        field("valueOf", reference("String.prototype.valueOf")),
    )),
    "String.prototype.toString" => both(native!(0, "toString")),
    "String.prototype.valueOf" => both(native!(0, "valueOf")),
    "Symbol" => both(object_shape!(FUNCTION, Native, ThrowTypeError; 0, "Symbol";
        field("prototype", reference("Symbol.prototype")),
        field("for", reference("Symbol.for")),
        field("keyFor", reference("Symbol.keyFor")),
        field("asyncIterator", Value::Symbol(SymbolId("asyncIterator"))),
        field("hasInstance", Value::Symbol(SymbolId("hasInstance"))),
        field("isConcatSpreadable", Value::Symbol(SymbolId("isConcatSpreadable"))),
        field("iterator", Value::Symbol(SymbolId("iterator"))),
        field("match", Value::Symbol(SymbolId("match"))),
        field("matchAll", Value::Symbol(SymbolId("matchAll"))),
        field("replace", Value::Symbol(SymbolId("replace"))),
        field("search", Value::Symbol(SymbolId("search"))),
        field("species", Value::Symbol(SymbolId("species"))),
        field("split", Value::Symbol(SymbolId("split"))),
        field("toPrimitive", Value::Symbol(SymbolId("toPrimitive"))),
        field("toStringTag", Value::Symbol(SymbolId("toStringTag"))),
        field("unscopables", Value::Symbol(SymbolId("unscopables"))),
    )),
    "Symbol.for" => both(native!(1, "for")),
    "Symbol.keyFor" => both(native!(1, "keyFor")),
    "Symbol.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("constructor", reference("Symbol")),
        accessor(StrKey("description"), "Symbol.prototype.get description", None),
        field("toString", reference("Symbol.prototype.toString")),
        field("valueOf", reference("Symbol.prototype.valueOf")),
        data(sym("toPrimitive"), reference("Symbol.prototype[@@toPrimitive]")),
        data(sym("toStringTag"), StrValue("Symbol")),
    )),
    "Symbol.prototype.get description" => both(native!(0, "get description")),
    "Symbol.prototype.toString" => both(native!(0, "toString")),
    "Symbol.prototype.valueOf" => both(native!(0, "valueOf")),
    "Symbol.prototype[@@toPrimitive]" => both(native!(1, "[Symbol.toPrimitive]")),
    "SyntaxError" => both(object_shape!(ERROR, Native, Native; 1, "SyntaxError";
        field("prototype", reference("SyntaxError.prototype")),
    )),
    "SyntaxError.prototype" => both(object_shape!(ERROR_PROTOTYPE, Absent, Absent;
        field("constructor", reference("SyntaxError")),
        field("message", StrValue("")),
        field("name", StrValue("SyntaxError")),
    )),
    "ThrowTypeError" => both(object_shape!(FUNCTION, ThrowTypeError, Absent;
        field("length", number(0.0)),
        field("name", StrValue("")),
    )),
    "TypeError" => both(object_shape!(ERROR, Native, Native; 1, "TypeError";
        field("prototype", reference("TypeError.prototype")),
    )),
    "TypeError.prototype" => both(object_shape!(ERROR_PROTOTYPE, Absent, Absent;
        field("constructor", reference("TypeError")),
        field("message", StrValue("")),
        field("name", StrValue("TypeError")),
    )),
    "TypedArray" => both(object_shape!(FUNCTION, ThrowTypeError, ThrowTypeError; 0, "TypedArray";
        field("prototype", reference("TypedArray.prototype")),
    )),
    "TypedArray.prototype" => both(object_shape!(OBJECT, Absent, Absent;
        field("constructor", reference("TypedArray")),
        accessor(StrKey("buffer"), "TypedArray.prototype.get buffer", None),
        accessor(StrKey("byteLength"), "TypedArray.prototype.get byteLength", None),
        accessor(StrKey("byteOffset"), "TypedArray.prototype.get byteOffset", None),
        accessor(StrKey("length"), "TypedArray.prototype.get length", None),
        field("subarray", reference("TypedArray.prototype.subarray")),
        accessor(sym("toStringTag"), "TypedArray.prototype.get [@@toStringTag]", None),
    )),
    "TypedArray.prototype.get [@@toStringTag]" => both(native!(0, "get [Symbol.toStringTag]")),
    "TypedArray.prototype.get buffer" => both(native!(0, "get buffer")),
    "TypedArray.prototype.get byteLength" => both(native!(0, "get byteLength")),
    "TypedArray.prototype.get byteOffset" => both(native!(0, "get byteOffset")),
    "TypedArray.prototype.get length" => both(native!(0, "get length")),
    "TypedArray.prototype.subarray" => both(native!(2, "subarray")),
    "URIError" => both(object_shape!(ERROR, Native, Native; 1, "URIError";
        field("prototype", reference("URIError.prototype")),
    )),
    "URIError.prototype" => both(object_shape!(ERROR_PROTOTYPE, Absent, Absent;
        field("constructor", reference("URIError")),
        field("message", StrValue("")),
        field("name", StrValue("URIError")),
    )),
    "Uint8Array" => both(object_shape!(Some(Id("TypedArray")), ThrowTypeError, Native; 3, "Uint8Array";
        field("prototype", reference("Uint8Array.prototype")),
        field("BYTES_PER_ELEMENT", number(1.0)),
    )),
    "Uint8Array.prototype" => both(object_shape!(Some(Id("TypedArray.prototype")), Absent, Absent;
        field("constructor", reference("Uint8Array")),
        field("BYTES_PER_ELEMENT", number(1.0)),
    )),
    "harden" => both(object_shape!(FUNCTION, Native, Absent; 1, "harden";)),
    "lockdown" => both(object_shape!(FUNCTION, Native, Absent; 0, "lockdown";)),
}

const fn v1_count() -> usize {
    let mut index = 0;
    let mut count = 0;
    while index < ENTRIES.len() {
        if ENTRIES[index].v1.is_some() {
            count += 1;
        }
        index += 1;
    }
    count
}

const fn v1_ids() -> [Id; v1_count()] {
    let mut ids = [IDS[0]; v1_count()];
    let mut index = 0;
    let mut output = 0;
    while index < IDS.len() {
        if ENTRIES[index].v1.is_some() {
            ids[output] = IDS[index];
            output += 1;
        }
        index += 1;
    }
    ids
}

static V1_IDS: &[Id] = &v1_ids();

fn index_of(name: &str) -> Option<usize> {
    IDS.binary_search_by(|candidate| candidate.name().cmp(name))
        .ok()
}

fn utf16_matches(name: &str, units: &[u16]) -> bool {
    name.encode_utf16().eq(units.iter().copied())
}

fn lookup_string(object: &Object, name: &[u16]) -> Option<&'static OwnProperty> {
    object
        .own
        .iter()
        .find(|p| matches!(p.key, StrKey(key) if utf16_matches(key, name)))
}

fn lookup_symbol(object: &Object, symbol: SymbolId) -> Option<&'static OwnProperty> {
    object.own.iter().find(|p| p.key == SymKey(symbol))
}

// req: INTRINSIC-SYMBOL-1
static SYMBOLS: &[SymbolId] = &[
    SymbolId("asyncIterator"),
    SymbolId("hasInstance"),
    SymbolId("isConcatSpreadable"),
    SymbolId("iterator"),
    SymbolId("match"),
    SymbolId("matchAll"),
    SymbolId("replace"),
    SymbolId("search"),
    SymbolId("species"),
    SymbolId("split"),
    SymbolId("toPrimitive"),
    SymbolId("toStringTag"),
    SymbolId("unscopables"),
];

const fn global(name: &'static str, value: GlobalValue) -> Global {
    Global {
        name,
        value,
        writable: false,
        enumerable: false,
        configurable: false,
    }
}

const fn intrinsic_global(name: &'static str) -> Global {
    global(name, GlobalValue::Static(reference(name)))
}

// req: INTRINSIC-GLOBALS-1, INTRINSIC-AUTHORITY-1
macro_rules! globals {
    ($($iterator:literal)?) => {
        &[
            global("globalThis", GlobalValue::CompartmentGlobal),
            global("Infinity", GlobalValue::Static(NumberBits(0x7ff0_0000_0000_0000))),
            global("NaN", GlobalValue::Static(NumberBits(0x7ff8_0000_0000_0000))),
            global("undefined", GlobalValue::Static(Value::Undefined)),
            intrinsic_global("AggregateError"),
            intrinsic_global("Array"),
            intrinsic_global("ArrayBuffer"),
            global("Compartment", GlobalValue::CompartmentConstructor),
            intrinsic_global("Error"),
            intrinsic_global("EvalError"),
            $(intrinsic_global($iterator),)?
            intrinsic_global("Map"),
            intrinsic_global("Object"),
            intrinsic_global("Promise"),
            intrinsic_global("RangeError"),
            intrinsic_global("ReferenceError"),
            intrinsic_global("Reflect"),
            intrinsic_global("String"),
            intrinsic_global("Symbol"),
            intrinsic_global("SyntaxError"),
            intrinsic_global("TypeError"),
            intrinsic_global("Uint8Array"),
            intrinsic_global("URIError"),
            intrinsic_global("harden"),
            intrinsic_global("lockdown"),
        ]
    };
}

static GLOBALS: &[Global] = globals!();
static GLOBALS_V2: &[Global] = globals!("Iterator");

fn protected(globals: &[Global], units: &[u16]) -> bool {
    utf16_matches("eval", units)
        || utf16_matches("Function", units)
        || globals.iter().any(|g| utf16_matches(g.name, units))
}

// req: INTRINSIC-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v1";

pub fn objects() -> &'static [Id] {
    V1_IDS
}

pub fn intrinsic(name: &str) -> Option<Id> {
    let index = index_of(name)?;
    ENTRIES[index].v1.as_ref().map(|_| IDS[index])
}

// req: INTRINSIC-ID-1, INTRINSIC-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    index_of(id.name())
        .and_then(|index| ENTRIES[index].v1.as_ref())
        .expect("identity is outside locked-realm-bootstrap-v1")
}

pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    lookup_string(object(id), key)
}

pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    lookup_symbol(object(id), key)
}

pub fn symbols() -> &'static [SymbolId] {
    SYMBOLS
}

pub fn symbol(name: &str) -> Option<SymbolId> {
    SYMBOLS.iter().copied().find(|symbol| symbol.name() == name)
}

pub fn initial_globals() -> &'static [Global] {
    GLOBALS
}

pub fn is_protected(name: &[u16]) -> bool {
    protected(initial_globals(), name)
}

// req: INTRINSIC-ID-1, INTRINSIC-SHAPE-1, INTRINSIC-GLOBALS-1
pub mod v2 {
    use super::{ENTRIES, GLOBALS_V2, Global, IDS, Id, Object, OwnProperty, SymbolId};
    use super::{index_of, lookup_string, lookup_symbol, protected};

    pub const PROFILE: &str = "locked-realm-bootstrap-v2";

    pub fn objects() -> &'static [Id] {
        IDS
    }

    pub fn intrinsic(name: &str) -> Option<Id> {
        index_of(name).map(|index| IDS[index])
    }

    pub fn object(id: Id) -> &'static Object {
        &ENTRIES[index_of(id.name()).expect("identity is outside locked-realm-bootstrap-v2")].v2
    }

    pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
        lookup_string(object(id), key)
    }

    pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
        lookup_symbol(object(id), key)
    }

    pub fn symbols() -> &'static [SymbolId] {
        super::symbols()
    }

    pub fn symbol(name: &str) -> Option<SymbolId> {
        super::symbol(name)
    }

    pub fn initial_globals() -> &'static [Global] {
        GLOBALS_V2
    }

    pub fn is_protected(name: &[u16]) -> bool {
        protected(initial_globals(), name)
    }
}
