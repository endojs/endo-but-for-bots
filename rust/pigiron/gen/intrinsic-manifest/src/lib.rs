#![forbid(unsafe_code)]

// req: INTRINSIC-ID-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(ObjectIndex);

// req: INTRINSIC-ID-1
impl Id {
    pub fn name(self) -> &'static str {
        OBJECT_NAMES[self.0 as usize]
    }
}

// req: INTRINSIC-SYMBOL-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SymbolId(SymbolIndex);

// req: INTRINSIC-SYMBOL-1
impl SymbolId {
    pub fn name(self) -> &'static str {
        SYMBOL_NAMES[self.0 as usize]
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

// req: INTRINSIC-ID-1
pub const PROFILE: &str = "locked-realm-bootstrap-v1";

// req: INTRINSIC-ID-1
pub fn objects() -> &'static [Id] {
    OBJECT_IDS
}

// req: INTRINSIC-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    let index = OBJECT_NAMES.binary_search(&name).ok()?;
    Some(OBJECT_IDS[index])
}

// req: INTRINSIC-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    &OBJECTS[id.0 as usize]
}

// req: INTRINSIC-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|entry| match entry.key {
        Key::String(name) => name.encode_utf16().eq(key.iter().copied()),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|entry| entry.key == Key::Symbol(key))
}

// req: INTRINSIC-SYMBOL-1
pub fn symbols() -> &'static [SymbolId] {
    SYMBOL_IDS
}

// req: INTRINSIC-SYMBOL-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    let index = SYMBOL_NAMES
        .iter()
        .position(|&candidate| candidate == name)?;
    Some(SYMBOL_IDS[index])
}

// req: INTRINSIC-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    INITIAL_GLOBALS
}

// req: INTRINSIC-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    INITIAL_GLOBALS
        .iter()
        .map(|global| global.name)
        .chain(["eval", "Function"])
        .any(|candidate| candidate.encode_utf16().eq(name.iter().copied()))
}

// req: INTRINSIC-ID-1
macro_rules! object_table {
    ($($id:ident, $name:literal => $object:expr;)*) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        enum ObjectIndex { $($id),* }

        const OBJECT_NAMES: &[&str] = &[$($name),*];
        const OBJECT_IDS: &[Id] = &[$(Id(ObjectIndex::$id)),*];
        static OBJECTS: &[Object] = &[$($object),*];
    };
}

// req: INTRINSIC-SYMBOL-1
macro_rules! symbol_table {
    ($($id:ident => $name:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        enum SymbolIndex { $($id),* }

        const SYMBOL_NAMES: &[&str] = &[$($name),*];
        const SYMBOL_IDS: &[SymbolId] = &[$(SymbolId(SymbolIndex::$id)),*];
        const SYMBOL_OWN: &[OwnProperty] = &[
            number("length", 0.0),
            string("name", "Symbol"),
            reference("prototype", SymbolPrototype),
            reference("for", SymbolFor),
            reference("keyFor", SymbolKeyFor),
            $(data(Key::String($name), Value::Symbol(SymbolId(SymbolIndex::$id)))),*
        ];
    };
}

// req: INTRINSIC-SYMBOL-1
symbol_table! {
    AsyncIterator => "asyncIterator",
    HasInstance => "hasInstance",
    IsConcatSpreadable => "isConcatSpreadable",
    Iterator => "iterator",
    Match => "match",
    MatchAll => "matchAll",
    Replace => "replace",
    Search => "search",
    Species => "species",
    Split => "split",
    ToPrimitive => "toPrimitive",
    ToStringTag => "toStringTag",
    Unscopables => "unscopables",
}

// req: INTRINSIC-CLOSED-1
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

// req: INTRINSIC-CLOSED-1
const fn accessor(key: Key, get: ObjectIndex, set: Option<Id>) -> OwnProperty {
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

const fn number(key: &'static str, value: f64) -> OwnProperty {
    data(Key::String(key), Value::NumberBits(value.to_bits()))
}

const fn string(key: &'static str, value: &'static str) -> OwnProperty {
    data(Key::String(key), Value::String(value))
}

const fn reference(key: &'static str, id: ObjectIndex) -> OwnProperty {
    data(Key::String(key), Value::Object(Id(id)))
}

const fn tag(value: &'static str) -> OwnProperty {
    data(Key::Symbol(SymbolId(ToStringTag)), Value::String(value))
}

// req: INTRINSIC-CLOSED-1, INTRINSIC-SHAPE-1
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

const fn ordinary(prototype: ObjectIndex, own: &'static [OwnProperty]) -> Object {
    shape(Some(Id(prototype)), Absent, Absent, own)
}

// req: INTRINSIC-SHAPE-1
macro_rules! function {
    ($prototype:ident, $call:ident, $construct:ident, $length:literal, $name:literal $(, $own:expr)* $(,)?) => {
        shape(
            Some(Id($prototype)),
            $call,
            $construct,
            &[number("length", $length), string("name", $name), $($own),*],
        )
    };
}

macro_rules! method {
    ($length:literal, $name:literal) => {
        function!(FunctionPrototype, Native, Absent, $length, $name)
    };
}

macro_rules! constructor {
    ($parent:ident, $call:ident, $length:literal, $name:literal, $prototype:ident $(, $own:expr)* $(,)?) => {
        function!(
            $parent, $call, Native, $length, $name,
            reference("prototype", $prototype) $(, $own)*
        )
    };
}

use Dispatch::{Absent, Native, ThrowTypeError as Throws};
use ObjectIndex::*;
use SymbolIndex::{HasInstance, Species, ToPrimitive, ToStringTag};

macro_rules! error_prototype {
    ($constructor:ident, $name:literal) => {
        ordinary(
            ErrorPrototype,
            &[
                reference("constructor", $constructor),
                string("message", ""),
                string("name", $name),
            ],
        )
    };
}

// Rows are in canonical ASCII order. The own-property lists follow ECMAScript key order.
// req: INTRINSIC-ID-1, INTRINSIC-SHAPE-1
object_table! {
    AggregateError, "AggregateError" =>
        constructor!(Error, Native, 2.0, "AggregateError", AggregateErrorPrototype);
    AggregateErrorPrototype, "AggregateError.prototype" =>
        error_prototype!(AggregateError, "AggregateError");
    Array, "Array" => constructor!(FunctionPrototype, Native, 1.0, "Array", ArrayPrototype);
    // req: INTRINSIC-LIBRARY-1
    ArrayPrototype, "Array.prototype" => ordinary(ObjectPrototype, &[
        number("length", 0.0),
        reference("constructor", Array),
        reference("join", ArrayJoin),
        reference("map", ArrayMap),
    ]);
    // req: INTRINSIC-LIBRARY-1
    ArrayJoin, "Array.prototype.join" => method!(1.0, "join");
    // req: INTRINSIC-LIBRARY-1
    ArrayMap, "Array.prototype.map" => method!(1.0, "map");
    ArrayBuffer, "ArrayBuffer" =>
        constructor!(FunctionPrototype, Throws, 1.0, "ArrayBuffer", ArrayBufferPrototype);
    ArrayBufferPrototype, "ArrayBuffer.prototype" => ordinary(ObjectPrototype, &[
        reference("constructor", ArrayBuffer),
        accessor(Key::String("byteLength"), ArrayBufferByteLength, None),
        tag("ArrayBuffer"),
    ]);
    ArrayBufferByteLength, "ArrayBuffer.prototype.get byteLength" => method!(0.0, "get byteLength");
    // req: INTRINSIC-AUTHORITY-1
    AsyncFunctionPrototype, "AsyncFunction.prototype" => ordinary(FunctionPrototype, &[
        reference("constructor", InertAsyncFunction),
        tag("AsyncFunction"),
    ]);
    // req: INTRINSIC-AUTHORITY-1
    CompartmentPrototype, "Compartment.prototype" => ordinary(ObjectPrototype, &[
        reference("evaluate", CompartmentEvaluate),
        accessor(Key::String("globalThis"), CompartmentGlobalThis, None),
    ]);
    CompartmentEvaluate, "Compartment.prototype.evaluate" => method!(1.0, "evaluate");
    CompartmentGlobalThis, "Compartment.prototype.get globalThis" => method!(0.0, "get globalThis");
    Error, "Error" => constructor!(FunctionPrototype, Native, 1.0, "Error", ErrorPrototype);
    ErrorPrototype, "Error.prototype" => ordinary(ObjectPrototype, &[
        reference("constructor", Error),
        string("message", ""),
        string("name", "Error"),
        reference("toString", ErrorToString),
    ]);
    ErrorToString, "Error.prototype.toString" => method!(0.0, "toString");
    EvalError, "EvalError" => constructor!(Error, Native, 1.0, "EvalError", EvalErrorPrototype);
    EvalErrorPrototype, "EvalError.prototype" =>
        error_prototype!(EvalError, "EvalError");
    // req: INTRINSIC-AUTHORITY-1, INTRINSIC-LIBRARY-1
    FunctionPrototype, "Function.prototype" => function!(ObjectPrototype, Native, Absent, 0.0, "",
        accessor(Key::String("arguments"), ThrowTypeError, Some(Id(ThrowTypeError))),
        accessor(Key::String("caller"), ThrowTypeError, Some(Id(ThrowTypeError))),
        reference("constructor", InertFunction),
        reference("apply", FunctionApply),
        reference("bind", FunctionBind),
        reference("call", FunctionCall),
        reference("toString", FunctionToString),
        data(Key::Symbol(SymbolId(HasInstance)), Value::Object(Id(FunctionHasInstance))),
    );
    FunctionApply, "Function.prototype.apply" => method!(2.0, "apply");
    FunctionBind, "Function.prototype.bind" => method!(1.0, "bind");
    // req: INTRINSIC-LIBRARY-1
    FunctionCall, "Function.prototype.call" => method!(1.0, "call");
    FunctionToString, "Function.prototype.toString" => method!(0.0, "toString");
    // req: INTRINSIC-LIBRARY-1
    FunctionHasInstance, "Function.prototype[@@hasInstance]" => method!(1.0, "[Symbol.hasInstance]");
    // req: INTRINSIC-AUTHORITY-1
    InertAsyncFunction, "InertAsyncFunction" => function!(InertFunction, Throws, Throws, 1.0, "AsyncFunction",
        reference("prototype", AsyncFunctionPrototype),
    );
    // req: INTRINSIC-AUTHORITY-1
    InertFunction, "InertFunction" => function!(FunctionPrototype, Throws, Throws, 1.0, "Function",
        reference("prototype", FunctionPrototype),
    );
    Map, "Map" => constructor!(FunctionPrototype, Throws, 0.0, "Map", MapPrototype);
    MapPrototype, "Map.prototype" => ordinary(ObjectPrototype, &[
        reference("constructor", Map),
        reference("delete", MapDelete),
        reference("get", MapGet),
        reference("has", MapHas),
        reference("set", MapSet),
        accessor(Key::String("size"), MapSize, None),
        tag("Map"),
    ]);
    MapDelete, "Map.prototype.delete" => method!(1.0, "delete");
    MapGet, "Map.prototype.get" => method!(1.0, "get");
    MapSize, "Map.prototype.get size" => method!(0.0, "get size");
    MapHas, "Map.prototype.has" => method!(1.0, "has");
    MapSet, "Map.prototype.set" => method!(2.0, "set");
    ObjectConstructor, "Object" => constructor!(FunctionPrototype, Native, 1.0, "Object", ObjectPrototype,
        reference("create", ObjectCreate),
        reference("defineProperty", ObjectDefineProperty),
        reference("freeze", ObjectFreeze),
        reference("getOwnPropertyDescriptor", ObjectGetOwnPropertyDescriptor),
        reference("getPrototypeOf", ObjectGetPrototypeOf),
        reference("isExtensible", ObjectIsExtensible),
        reference("isFrozen", ObjectIsFrozen),
        reference("keys", ObjectKeys),
        reference("preventExtensions", ObjectPreventExtensions),
        reference("setPrototypeOf", ObjectSetPrototypeOf),
    );
    ObjectCreate, "Object.create" => method!(2.0, "create");
    ObjectDefineProperty, "Object.defineProperty" => method!(3.0, "defineProperty");
    ObjectFreeze, "Object.freeze" => method!(1.0, "freeze");
    ObjectGetOwnPropertyDescriptor, "Object.getOwnPropertyDescriptor" => method!(2.0, "getOwnPropertyDescriptor");
    ObjectGetPrototypeOf, "Object.getPrototypeOf" => method!(1.0, "getPrototypeOf");
    ObjectIsExtensible, "Object.isExtensible" => method!(1.0, "isExtensible");
    ObjectIsFrozen, "Object.isFrozen" => method!(1.0, "isFrozen");
    ObjectKeys, "Object.keys" => method!(1.0, "keys");
    ObjectPreventExtensions, "Object.preventExtensions" => method!(1.0, "preventExtensions");
    ObjectPrototype, "Object.prototype" => shape(None, Absent, Absent, &[
        reference("constructor", ObjectConstructor),
        reference("hasOwnProperty", ObjectHasOwnProperty),
        reference("isPrototypeOf", ObjectIsPrototypeOf),
        reference("propertyIsEnumerable", ObjectPropertyIsEnumerable),
        reference("toLocaleString", ObjectToLocaleString),
        reference("toString", ObjectToString),
        reference("valueOf", ObjectValueOf),
    ]);
    ObjectHasOwnProperty, "Object.prototype.hasOwnProperty" => method!(1.0, "hasOwnProperty");
    ObjectIsPrototypeOf, "Object.prototype.isPrototypeOf" => method!(1.0, "isPrototypeOf");
    ObjectPropertyIsEnumerable, "Object.prototype.propertyIsEnumerable" => method!(1.0, "propertyIsEnumerable");
    ObjectToLocaleString, "Object.prototype.toLocaleString" => method!(0.0, "toLocaleString");
    ObjectToString, "Object.prototype.toString" => method!(0.0, "toString");
    ObjectValueOf, "Object.prototype.valueOf" => method!(0.0, "valueOf");
    ObjectSetPrototypeOf, "Object.setPrototypeOf" => method!(2.0, "setPrototypeOf");
    Promise, "Promise" => constructor!(FunctionPrototype, Throws, 1.0, "Promise", PromisePrototype,
        accessor(Key::Symbol(SymbolId(Species)), PromiseSpecies, None),
    );
    PromiseSpecies, "Promise.get [@@species]" => method!(0.0, "get [Symbol.species]");
    PromisePrototype, "Promise.prototype" => ordinary(ObjectPrototype, &[
        reference("constructor", Promise),
        reference("then", PromiseThen),
        tag("Promise"),
    ]);
    PromiseThen, "Promise.prototype.then" => method!(2.0, "then");
    RangeError, "RangeError" => constructor!(Error, Native, 1.0, "RangeError", RangeErrorPrototype);
    RangeErrorPrototype, "RangeError.prototype" =>
        error_prototype!(RangeError, "RangeError");
    ReferenceError, "ReferenceError" => constructor!(Error, Native, 1.0, "ReferenceError", ReferenceErrorPrototype);
    ReferenceErrorPrototype, "ReferenceError.prototype" =>
        error_prototype!(ReferenceError, "ReferenceError");
    Reflect, "Reflect" => ordinary(ObjectPrototype, &[reference("ownKeys", ReflectOwnKeys), tag("Reflect")]);
    ReflectOwnKeys, "Reflect.ownKeys" => method!(1.0, "ownKeys");
    // req: INTRINSIC-LIBRARY-1
    StringConstructor, "String" => constructor!(FunctionPrototype, Native, 1.0, "String", StringPrototype);
    // req: INTRINSIC-LIBRARY-1
    StringPrototype, "String.prototype" => ordinary(ObjectPrototype, &[
        number("length", 0.0),
        reference("constructor", StringConstructor),
        reference("toString", StringToString),
        reference("valueOf", StringValueOf),
    ]);
    // req: INTRINSIC-LIBRARY-1
    StringToString, "String.prototype.toString" => method!(0.0, "toString");
    // req: INTRINSIC-LIBRARY-1
    StringValueOf, "String.prototype.valueOf" => method!(0.0, "valueOf");
    // req: INTRINSIC-SYMBOL-1
    Symbol, "Symbol" => shape(Some(Id(FunctionPrototype)), Native, Throws, SYMBOL_OWN);
    SymbolFor, "Symbol.for" => method!(1.0, "for");
    SymbolKeyFor, "Symbol.keyFor" => method!(1.0, "keyFor");
    SymbolPrototype, "Symbol.prototype" => ordinary(ObjectPrototype, &[
        reference("constructor", Symbol),
        accessor(Key::String("description"), SymbolDescription, None),
        reference("toString", SymbolToString),
        reference("valueOf", SymbolValueOf),
        data(Key::Symbol(SymbolId(ToPrimitive)), Value::Object(Id(SymbolToPrimitive))),
        tag("Symbol"),
    ]);
    SymbolDescription, "Symbol.prototype.get description" => method!(0.0, "get description");
    SymbolToString, "Symbol.prototype.toString" => method!(0.0, "toString");
    SymbolValueOf, "Symbol.prototype.valueOf" => method!(0.0, "valueOf");
    SymbolToPrimitive, "Symbol.prototype[@@toPrimitive]" => method!(1.0, "[Symbol.toPrimitive]");
    SyntaxError, "SyntaxError" => constructor!(Error, Native, 1.0, "SyntaxError", SyntaxErrorPrototype);
    SyntaxErrorPrototype, "SyntaxError.prototype" =>
        error_prototype!(SyntaxError, "SyntaxError");
    ThrowTypeError, "ThrowTypeError" => function!(FunctionPrototype, Throws, Absent, 0.0, "");
    TypeError, "TypeError" => constructor!(Error, Native, 1.0, "TypeError", TypeErrorPrototype);
    TypeErrorPrototype, "TypeError.prototype" =>
        error_prototype!(TypeError, "TypeError");
    TypedArray, "TypedArray" => function!(FunctionPrototype, Throws, Throws, 0.0, "TypedArray",
        reference("prototype", TypedArrayPrototype),
    );
    TypedArrayPrototype, "TypedArray.prototype" => ordinary(ObjectPrototype, &[
        reference("constructor", TypedArray),
        accessor(Key::String("buffer"), TypedArrayBuffer, None),
        accessor(Key::String("byteLength"), TypedArrayByteLength, None),
        accessor(Key::String("byteOffset"), TypedArrayByteOffset, None),
        accessor(Key::String("length"), TypedArrayLength, None),
        reference("subarray", TypedArraySubarray),
        accessor(Key::Symbol(SymbolId(ToStringTag)), TypedArrayToStringTag, None),
    ]);
    TypedArrayToStringTag, "TypedArray.prototype.get [@@toStringTag]" => method!(0.0, "get [Symbol.toStringTag]");
    TypedArrayBuffer, "TypedArray.prototype.get buffer" => method!(0.0, "get buffer");
    TypedArrayByteLength, "TypedArray.prototype.get byteLength" => method!(0.0, "get byteLength");
    TypedArrayByteOffset, "TypedArray.prototype.get byteOffset" => method!(0.0, "get byteOffset");
    TypedArrayLength, "TypedArray.prototype.get length" => method!(0.0, "get length");
    TypedArraySubarray, "TypedArray.prototype.subarray" => method!(2.0, "subarray");
    UriError, "URIError" => constructor!(Error, Native, 1.0, "URIError", UriErrorPrototype);
    UriErrorPrototype, "URIError.prototype" =>
        error_prototype!(UriError, "URIError");
    Uint8Array, "Uint8Array" => constructor!(TypedArray, Throws, 3.0, "Uint8Array", Uint8ArrayPrototype,
        number("BYTES_PER_ELEMENT", 1.0),
    );
    Uint8ArrayPrototype, "Uint8Array.prototype" => ordinary(TypedArrayPrototype, &[
        reference("constructor", Uint8Array),
        number("BYTES_PER_ELEMENT", 1.0),
    ]);
    // req: INTRINSIC-AUTHORITY-1
    Harden, "harden" => method!(1.0, "harden");
    // req: INTRINSIC-AUTHORITY-1
    Lockdown, "lockdown" => method!(0.0, "lockdown");
}

// req: INTRINSIC-GLOBALS-1
const fn global(name: &'static str, value: GlobalValue) -> Global {
    Global {
        name,
        value,
        writable: false,
        enumerable: false,
        configurable: false,
    }
}

const fn static_object(name: &'static str, id: ObjectIndex) -> Global {
    global(name, GlobalValue::Static(Value::Object(Id(id))))
}

// req: INTRINSIC-GLOBALS-1, INTRINSIC-AUTHORITY-1
static INITIAL_GLOBALS: &[Global] = &[
    global("globalThis", GlobalValue::CompartmentGlobal),
    global(
        "Infinity",
        GlobalValue::Static(Value::NumberBits(0x7ff0_0000_0000_0000)),
    ),
    global(
        "NaN",
        GlobalValue::Static(Value::NumberBits(0x7ff8_0000_0000_0000)),
    ),
    global("undefined", GlobalValue::Static(Value::Undefined)),
    static_object("AggregateError", AggregateError),
    static_object("Array", Array),
    static_object("ArrayBuffer", ArrayBuffer),
    global("Compartment", GlobalValue::CompartmentConstructor),
    static_object("Error", Error),
    static_object("EvalError", EvalError),
    static_object("Map", Map),
    static_object("Object", ObjectConstructor),
    static_object("Promise", Promise),
    static_object("RangeError", RangeError),
    static_object("ReferenceError", ReferenceError),
    static_object("Reflect", Reflect),
    static_object("String", StringConstructor),
    static_object("Symbol", Symbol),
    static_object("SyntaxError", SyntaxError),
    static_object("TypeError", TypeError),
    static_object("Uint8Array", Uint8Array),
    static_object("URIError", UriError),
    static_object("harden", Harden),
    static_object("lockdown", Lockdown),
];
