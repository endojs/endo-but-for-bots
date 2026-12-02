#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(Identity);

impl Id {
    pub fn name(self) -> &'static str {
        ENTRIES[self.0 as usize].0
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SymbolId(SymbolIdentity);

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
macro_rules! define_graph {
    ($($identity:ident => $name:literal: $object:expr;)*) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        enum Identity {
            $($identity,)*
        }

        static IDS: &[Id] = &[$(Id(Identity::$identity),)*];
        static ENTRIES: &[(&str, Object)] = &[$(($name, $object),)*];
    };
}

use Dispatch::{Absent, Native, ThrowTypeError};

// req: INTRINSIC-SHAPE-1, INTRINSIC-CLOSED-1
const fn frozen(
    prototype: Option<Identity>,
    call: Dispatch,
    construct: Dispatch,
    own: &'static [OwnProperty],
) -> Object {
    Object {
        prototype: match prototype {
            Some(identity) => Some(Id(identity)),
            None => None,
        },
        call,
        construct,
        extensible: false,
        own,
    }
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

// req: INTRINSIC-SHAPE-1, INTRINSIC-CLOSED-1
const fn accessor(key: Key, get: Identity, set: Option<Identity>) -> OwnProperty {
    OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Accessor {
            get: Some(Id(get)),
            set: match set {
                Some(identity) => Some(Id(identity)),
                None => None,
            },
        },
    }
}

const fn length(value: f64) -> OwnProperty {
    data(Key::String("length"), Value::NumberBits(value.to_bits()))
}

const fn name(value: &'static str) -> OwnProperty {
    data(Key::String("name"), Value::String(value))
}

const fn link(key: &'static str, target: Identity) -> OwnProperty {
    data(Key::String(key), Value::Object(Id(target)))
}

// req: INTRINSIC-SHAPE-1
macro_rules! method {
    ($name:literal, $length:literal) => {
        frozen(
            Some(I::FunctionPrototype),
            Native,
            Absent,
            &[length($length), name($name)],
        )
    };
}

// req: INTRINSIC-SYMBOL-1
macro_rules! well_known_symbols {
    ($($identity:ident => $symbol:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        enum SymbolIdentity {
            $($identity,)+
        }

        static SYMBOLS: &[SymbolId] = &[$(SymbolId(SymbolIdentity::$identity),)+];
        static SYMBOL_NAMES: &[&str] = &[$($symbol,)+];

        const SYMBOL_OBJECT: Object = frozen(
            Some(I::FunctionPrototype),
            Native,
            ThrowTypeError,
            &[
                length(0.0),
                name("Symbol"),
                link("prototype", I::SymbolPrototype),
                link("for", I::SymbolFor),
                link("keyFor", I::SymbolKeyFor),
                $(data(Key::String($symbol), Value::Symbol(SymbolId(SymbolIdentity::$identity))),)+
            ],
        );
    };
}

// req: INTRINSIC-SYMBOL-1, INTRINSIC-SHAPE-1
well_known_symbols![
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
];

use Identity as I;
use SymbolIdentity as S;

// req: INTRINSIC-ID-1, INTRINSIC-SHAPE-1, INTRINSIC-CLOSED-1, INTRINSIC-AUTHORITY-1
define_graph! {
    AggregateError => "AggregateError": frozen(Some(I::Error), Native, Native, &[
        length(2.0),
        name("AggregateError"),
        link("prototype", I::AggregateErrorPrototype),
    ]);
    AggregateErrorPrototype => "AggregateError.prototype": frozen(Some(I::ErrorPrototype), Absent, Absent, &[
        link("constructor", I::AggregateError),
        data(Key::String("message"), Value::String("")),
        name("AggregateError"),
    ]);
    Array => "Array": frozen(Some(I::FunctionPrototype), Native, Native, &[
        length(1.0),
        name("Array"),
        link("prototype", I::ArrayPrototype),
    ]);
    ArrayPrototype => "Array.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        length(0.0),
        link("constructor", I::Array),
    ]);
    ArrayBuffer => "ArrayBuffer": frozen(Some(I::FunctionPrototype), ThrowTypeError, Native, &[
        length(1.0),
        name("ArrayBuffer"),
        link("prototype", I::ArrayBufferPrototype),
    ]);
    ArrayBufferPrototype => "ArrayBuffer.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("constructor", I::ArrayBuffer),
        accessor(Key::String("byteLength"), I::ArrayBufferPrototypeGetByteLength, None),
        data(Key::Symbol(SymbolId(S::ToStringTag)), Value::String("ArrayBuffer")),
    ]);
    ArrayBufferPrototypeGetByteLength => "ArrayBuffer.prototype.get byteLength": method!("get byteLength", 0.0);
    AsyncFunctionPrototype => "AsyncFunction.prototype": frozen(Some(I::FunctionPrototype), Absent, Absent, &[
        link("constructor", I::InertAsyncFunction),
        data(Key::Symbol(SymbolId(S::ToStringTag)), Value::String("AsyncFunction")),
    ]);
    CompartmentPrototype => "Compartment.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("evaluate", I::CompartmentPrototypeEvaluate),
        accessor(Key::String("globalThis"), I::CompartmentPrototypeGetGlobalThis, None),
    ]);
    CompartmentPrototypeEvaluate => "Compartment.prototype.evaluate": method!("evaluate", 1.0);
    CompartmentPrototypeGetGlobalThis => "Compartment.prototype.get globalThis": method!("get globalThis", 0.0);
    Error => "Error": frozen(Some(I::FunctionPrototype), Native, Native, &[
        length(1.0),
        name("Error"),
        link("prototype", I::ErrorPrototype),
    ]);
    ErrorPrototype => "Error.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("constructor", I::Error),
        data(Key::String("message"), Value::String("")),
        name("Error"),
        link("toString", I::ErrorPrototypeToString),
    ]);
    ErrorPrototypeToString => "Error.prototype.toString": method!("toString", 0.0);
    EvalError => "EvalError": frozen(Some(I::Error), Native, Native, &[
        length(1.0),
        name("EvalError"),
        link("prototype", I::EvalErrorPrototype),
    ]);
    EvalErrorPrototype => "EvalError.prototype": frozen(Some(I::ErrorPrototype), Absent, Absent, &[
        link("constructor", I::EvalError),
        data(Key::String("message"), Value::String("")),
        name("EvalError"),
    ]);
    FunctionPrototype => "Function.prototype": frozen(Some(I::ObjectPrototype), Native, Absent, &[
        length(0.0),
        name(""),
        accessor(Key::String("arguments"), I::ThrowTypeError, Some(I::ThrowTypeError)),
        accessor(Key::String("caller"), I::ThrowTypeError, Some(I::ThrowTypeError)),
        link("constructor", I::InertFunction),
        link("apply", I::FunctionPrototypeApply),
        link("bind", I::FunctionPrototypeBind),
        link("call", I::FunctionPrototypeCall),
        link("toString", I::FunctionPrototypeToString),
        data(Key::Symbol(SymbolId(S::HasInstance)), Value::Object(Id(I::FunctionPrototypeHasInstance))),
    ]);
    FunctionPrototypeApply => "Function.prototype.apply": method!("apply", 2.0);
    FunctionPrototypeBind => "Function.prototype.bind": method!("bind", 1.0);
    FunctionPrototypeCall => "Function.prototype.call": method!("call", 1.0);
    FunctionPrototypeToString => "Function.prototype.toString": method!("toString", 0.0);
    FunctionPrototypeHasInstance => "Function.prototype[@@hasInstance]": method!("[Symbol.hasInstance]", 1.0);
    InertAsyncFunction => "InertAsyncFunction": frozen(Some(I::InertFunction), ThrowTypeError, ThrowTypeError, &[
        length(1.0),
        name("AsyncFunction"),
        link("prototype", I::AsyncFunctionPrototype),
    ]);
    InertFunction => "InertFunction": frozen(Some(I::FunctionPrototype), ThrowTypeError, ThrowTypeError, &[
        length(1.0),
        name("Function"),
        link("prototype", I::FunctionPrototype),
    ]);
    Map => "Map": frozen(Some(I::FunctionPrototype), ThrowTypeError, Native, &[
        length(0.0),
        name("Map"),
        link("prototype", I::MapPrototype),
    ]);
    MapPrototype => "Map.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("constructor", I::Map),
        link("delete", I::MapPrototypeDelete),
        link("get", I::MapPrototypeGet),
        link("has", I::MapPrototypeHas),
        link("set", I::MapPrototypeSet),
        accessor(Key::String("size"), I::MapPrototypeGetSize, None),
        data(Key::Symbol(SymbolId(S::ToStringTag)), Value::String("Map")),
    ]);
    MapPrototypeDelete => "Map.prototype.delete": method!("delete", 1.0);
    MapPrototypeGet => "Map.prototype.get": method!("get", 1.0);
    MapPrototypeGetSize => "Map.prototype.get size": method!("get size", 0.0);
    MapPrototypeHas => "Map.prototype.has": method!("has", 1.0);
    MapPrototypeSet => "Map.prototype.set": method!("set", 2.0);
    Object => "Object": frozen(Some(I::FunctionPrototype), Native, Native, &[
        length(1.0),
        name("Object"),
        link("prototype", I::ObjectPrototype),
        link("create", I::ObjectCreate),
        link("defineProperty", I::ObjectDefineProperty),
        link("freeze", I::ObjectFreeze),
        link("getOwnPropertyDescriptor", I::ObjectGetOwnPropertyDescriptor),
        link("getPrototypeOf", I::ObjectGetPrototypeOf),
        link("isExtensible", I::ObjectIsExtensible),
        link("isFrozen", I::ObjectIsFrozen),
        link("keys", I::ObjectKeys),
        link("preventExtensions", I::ObjectPreventExtensions),
        link("setPrototypeOf", I::ObjectSetPrototypeOf),
    ]);
    ObjectCreate => "Object.create": method!("create", 2.0);
    ObjectDefineProperty => "Object.defineProperty": method!("defineProperty", 3.0);
    ObjectFreeze => "Object.freeze": method!("freeze", 1.0);
    ObjectGetOwnPropertyDescriptor => "Object.getOwnPropertyDescriptor": method!("getOwnPropertyDescriptor", 2.0);
    ObjectGetPrototypeOf => "Object.getPrototypeOf": method!("getPrototypeOf", 1.0);
    ObjectIsExtensible => "Object.isExtensible": method!("isExtensible", 1.0);
    ObjectIsFrozen => "Object.isFrozen": method!("isFrozen", 1.0);
    ObjectKeys => "Object.keys": method!("keys", 1.0);
    ObjectPreventExtensions => "Object.preventExtensions": method!("preventExtensions", 1.0);
    ObjectPrototype => "Object.prototype": frozen(None, Absent, Absent, &[
        link("constructor", I::Object),
        link("hasOwnProperty", I::ObjectPrototypeHasOwnProperty),
        link("isPrototypeOf", I::ObjectPrototypeIsPrototypeOf),
        link("propertyIsEnumerable", I::ObjectPrototypePropertyIsEnumerable),
        link("toLocaleString", I::ObjectPrototypeToLocaleString),
        link("toString", I::ObjectPrototypeToString),
        link("valueOf", I::ObjectPrototypeValueOf),
    ]);
    ObjectPrototypeHasOwnProperty => "Object.prototype.hasOwnProperty": method!("hasOwnProperty", 1.0);
    ObjectPrototypeIsPrototypeOf => "Object.prototype.isPrototypeOf": method!("isPrototypeOf", 1.0);
    ObjectPrototypePropertyIsEnumerable => "Object.prototype.propertyIsEnumerable": method!("propertyIsEnumerable", 1.0);
    ObjectPrototypeToLocaleString => "Object.prototype.toLocaleString": method!("toLocaleString", 0.0);
    ObjectPrototypeToString => "Object.prototype.toString": method!("toString", 0.0);
    ObjectPrototypeValueOf => "Object.prototype.valueOf": method!("valueOf", 0.0);
    ObjectSetPrototypeOf => "Object.setPrototypeOf": method!("setPrototypeOf", 2.0);
    Promise => "Promise": frozen(Some(I::FunctionPrototype), ThrowTypeError, Native, &[
        length(1.0),
        name("Promise"),
        link("prototype", I::PromisePrototype),
        accessor(Key::Symbol(SymbolId(S::Species)), I::PromiseGetSpecies, None),
    ]);
    PromiseGetSpecies => "Promise.get [@@species]": method!("get [Symbol.species]", 0.0);
    PromisePrototype => "Promise.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("constructor", I::Promise),
        link("then", I::PromisePrototypeThen),
        data(Key::Symbol(SymbolId(S::ToStringTag)), Value::String("Promise")),
    ]);
    PromisePrototypeThen => "Promise.prototype.then": method!("then", 2.0);
    RangeError => "RangeError": frozen(Some(I::Error), Native, Native, &[
        length(1.0),
        name("RangeError"),
        link("prototype", I::RangeErrorPrototype),
    ]);
    RangeErrorPrototype => "RangeError.prototype": frozen(Some(I::ErrorPrototype), Absent, Absent, &[
        link("constructor", I::RangeError),
        data(Key::String("message"), Value::String("")),
        name("RangeError"),
    ]);
    ReferenceError => "ReferenceError": frozen(Some(I::Error), Native, Native, &[
        length(1.0),
        name("ReferenceError"),
        link("prototype", I::ReferenceErrorPrototype),
    ]);
    ReferenceErrorPrototype => "ReferenceError.prototype": frozen(Some(I::ErrorPrototype), Absent, Absent, &[
        link("constructor", I::ReferenceError),
        data(Key::String("message"), Value::String("")),
        name("ReferenceError"),
    ]);
    Reflect => "Reflect": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("ownKeys", I::ReflectOwnKeys),
        data(Key::Symbol(SymbolId(S::ToStringTag)), Value::String("Reflect")),
    ]);
    ReflectOwnKeys => "Reflect.ownKeys": method!("ownKeys", 1.0);
    Symbol => "Symbol": SYMBOL_OBJECT;
    SymbolFor => "Symbol.for": method!("for", 1.0);
    SymbolKeyFor => "Symbol.keyFor": method!("keyFor", 1.0);
    SymbolPrototype => "Symbol.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("constructor", I::Symbol),
        accessor(Key::String("description"), I::SymbolPrototypeGetDescription, None),
        link("toString", I::SymbolPrototypeToString),
        link("valueOf", I::SymbolPrototypeValueOf),
        data(Key::Symbol(SymbolId(S::ToPrimitive)), Value::Object(Id(I::SymbolPrototypeToPrimitive))),
        data(Key::Symbol(SymbolId(S::ToStringTag)), Value::String("Symbol")),
    ]);
    SymbolPrototypeGetDescription => "Symbol.prototype.get description": method!("get description", 0.0);
    SymbolPrototypeToString => "Symbol.prototype.toString": method!("toString", 0.0);
    SymbolPrototypeValueOf => "Symbol.prototype.valueOf": method!("valueOf", 0.0);
    SymbolPrototypeToPrimitive => "Symbol.prototype[@@toPrimitive]": method!("[Symbol.toPrimitive]", 1.0);
    SyntaxError => "SyntaxError": frozen(Some(I::Error), Native, Native, &[
        length(1.0),
        name("SyntaxError"),
        link("prototype", I::SyntaxErrorPrototype),
    ]);
    SyntaxErrorPrototype => "SyntaxError.prototype": frozen(Some(I::ErrorPrototype), Absent, Absent, &[
        link("constructor", I::SyntaxError),
        data(Key::String("message"), Value::String("")),
        name("SyntaxError"),
    ]);
    ThrowTypeError => "ThrowTypeError": frozen(Some(I::FunctionPrototype), ThrowTypeError, Absent, &[
        length(0.0),
        name(""),
    ]);
    TypeError => "TypeError": frozen(Some(I::Error), Native, Native, &[
        length(1.0),
        name("TypeError"),
        link("prototype", I::TypeErrorPrototype),
    ]);
    TypeErrorPrototype => "TypeError.prototype": frozen(Some(I::ErrorPrototype), Absent, Absent, &[
        link("constructor", I::TypeError),
        data(Key::String("message"), Value::String("")),
        name("TypeError"),
    ]);
    TypedArray => "TypedArray": frozen(Some(I::FunctionPrototype), ThrowTypeError, ThrowTypeError, &[
        length(0.0),
        name("TypedArray"),
        link("prototype", I::TypedArrayPrototype),
    ]);
    TypedArrayPrototype => "TypedArray.prototype": frozen(Some(I::ObjectPrototype), Absent, Absent, &[
        link("constructor", I::TypedArray),
        accessor(Key::String("buffer"), I::TypedArrayPrototypeGetBuffer, None),
        accessor(Key::String("byteLength"), I::TypedArrayPrototypeGetByteLength, None),
        accessor(Key::String("byteOffset"), I::TypedArrayPrototypeGetByteOffset, None),
        accessor(Key::String("length"), I::TypedArrayPrototypeGetLength, None),
        link("subarray", I::TypedArrayPrototypeSubarray),
        accessor(Key::Symbol(SymbolId(S::ToStringTag)), I::TypedArrayPrototypeGetToStringTag, None),
    ]);
    TypedArrayPrototypeGetToStringTag => "TypedArray.prototype.get [@@toStringTag]": method!("get [Symbol.toStringTag]", 0.0);
    TypedArrayPrototypeGetBuffer => "TypedArray.prototype.get buffer": method!("get buffer", 0.0);
    TypedArrayPrototypeGetByteLength => "TypedArray.prototype.get byteLength": method!("get byteLength", 0.0);
    TypedArrayPrototypeGetByteOffset => "TypedArray.prototype.get byteOffset": method!("get byteOffset", 0.0);
    TypedArrayPrototypeGetLength => "TypedArray.prototype.get length": method!("get length", 0.0);
    TypedArrayPrototypeSubarray => "TypedArray.prototype.subarray": method!("subarray", 2.0);
    URIError => "URIError": frozen(Some(I::Error), Native, Native, &[
        length(1.0),
        name("URIError"),
        link("prototype", I::URIErrorPrototype),
    ]);
    URIErrorPrototype => "URIError.prototype": frozen(Some(I::ErrorPrototype), Absent, Absent, &[
        link("constructor", I::URIError),
        data(Key::String("message"), Value::String("")),
        name("URIError"),
    ]);
    Uint8Array => "Uint8Array": frozen(Some(I::TypedArray), ThrowTypeError, Native, &[
        length(3.0),
        name("Uint8Array"),
        link("prototype", I::Uint8ArrayPrototype),
        data(Key::String("BYTES_PER_ELEMENT"), Value::NumberBits(1.0_f64.to_bits())),
    ]);
    Uint8ArrayPrototype => "Uint8Array.prototype": frozen(Some(I::TypedArrayPrototype), Absent, Absent, &[
        link("constructor", I::Uint8Array),
        data(Key::String("BYTES_PER_ELEMENT"), Value::NumberBits(1.0_f64.to_bits())),
    ]);
    Harden => "harden": frozen(Some(I::FunctionPrototype), Native, Absent, &[
        length(1.0),
        name("harden"),
    ]);
    Lockdown => "lockdown": frozen(Some(I::FunctionPrototype), Native, Absent, &[
        length(0.0),
        name("lockdown"),
    ]);
}

// req: INTRINSIC-ID-1
pub fn objects() -> &'static [Id] {
    IDS
}

// req: INTRINSIC-ID-1
pub fn intrinsic(name: &str) -> Option<Id> {
    ENTRIES
        .binary_search_by(|(canonical, _)| canonical.cmp(&name))
        .ok()
        .map(|index| IDS[index])
}

// req: INTRINSIC-SHAPE-1
pub fn object(id: Id) -> &'static Object {
    &ENTRIES[id.0 as usize].1
}

// req: INTRINSIC-SHAPE-1, INTRINSIC-GLOBALS-1
fn matches_utf16(name: &str, key: &[u16]) -> bool {
    name.encode_utf16().eq(key.iter().copied())
}

// req: INTRINSIC-SHAPE-1
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
    object(id).own.iter().find(|own| match own.key {
        Key::String(name) => matches_utf16(name, key),
        Key::Symbol(_) => false,
    })
}

// req: INTRINSIC-SHAPE-1
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
    object(id)
        .own
        .iter()
        .find(|own| own.key == Key::Symbol(key))
}

// req: INTRINSIC-SYMBOL-1
pub fn symbols() -> &'static [SymbolId] {
    SYMBOLS
}

// req: INTRINSIC-SYMBOL-1
pub fn symbol(name: &str) -> Option<SymbolId> {
    SYMBOLS.iter().copied().find(|symbol| symbol.name() == name)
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

const fn global_object(identity: Identity) -> Global {
    let (name, _) = ENTRIES[identity as usize];
    global(name, GlobalValue::Static(Value::Object(Id(identity))))
}

// req: INTRINSIC-GLOBALS-1, INTRINSIC-AUTHORITY-1
static GLOBALS: &[Global] = &[
    global("globalThis", GlobalValue::CompartmentGlobal),
    global(
        "Infinity",
        GlobalValue::Static(Value::NumberBits(0x7ff0000000000000)),
    ),
    global(
        "NaN",
        GlobalValue::Static(Value::NumberBits(0x7ff8000000000000)),
    ),
    global("undefined", GlobalValue::Static(Value::Undefined)),
    global_object(I::AggregateError),
    global_object(I::Array),
    global_object(I::ArrayBuffer),
    global("Compartment", GlobalValue::CompartmentConstructor),
    global_object(I::Error),
    global_object(I::EvalError),
    global_object(I::Map),
    global_object(I::Object),
    global_object(I::Promise),
    global_object(I::RangeError),
    global_object(I::ReferenceError),
    global_object(I::Reflect),
    global_object(I::Symbol),
    global_object(I::SyntaxError),
    global_object(I::TypeError),
    global_object(I::Uint8Array),
    global_object(I::URIError),
    global_object(I::Harden),
    global_object(I::Lockdown),
];

// req: INTRINSIC-GLOBALS-1
pub fn initial_globals() -> &'static [Global] {
    GLOBALS
}

// req: INTRINSIC-GLOBALS-1
pub fn is_protected(name: &[u16]) -> bool {
    matches_utf16("eval", name)
        || matches_utf16("Function", name)
        || GLOBALS
            .iter()
            .any(|global| matches_utf16(global.name, name))
}
