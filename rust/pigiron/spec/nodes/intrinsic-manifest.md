---
id: intrinsic-manifest
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC
depends: []
---

# Locked intrinsic manifest

## Contract

The manifest supplies canonical identities, ordered own descriptors, prototype links,
and initial-global recipes for the staged native realm integration
`locked-realm-bootstrap-v2`.
This revision extends `locked-realm-bootstrap-v1` with the Array iterator path,
the shared Iterator prototype and its constructor, and three Promise static methods.
The tables below enumerate the entire staged graph, including the inherited bootstrap
entries.
The [release inventory](../registries/intrinsic-release.md) tracks the full
`strict-core-v1` surface.

A VM advertises this revision only after it installs the graph and wires the specified
dispatch, prototype lookup, heap and fuel behavior.
Any portable execution profile adopting this revision needs a distinct wire/profile
tuple and a checkpoint compatibility boundary.
Existing profiles, including profile 5, keep their original installation and
validation rules.
An old artifact, checkpoint, grant or saved continuation cannot acquire the new graph
by relabeling.
Validate canonical references against the manifest revision selected by the enclosing
profile, even when a later revision uses the same spelling for a shared identity.

```rust
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);
impl Id { pub fn name(self) -> &'static str; }

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SymbolId(/* private */);
impl SymbolId { pub fn name(self) -> &'static str; }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key { String(&'static str), Symbol(SymbolId) }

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
pub enum Dispatch { Absent, Native, ThrowTypeError }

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

pub const PROFILE: &str = "locked-realm-bootstrap-v1";
pub fn objects() -> &'static [Id];
pub fn intrinsic(name: &str) -> Option<Id>;
pub fn object(id: Id) -> &'static Object;
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty>;
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty>;
pub fn symbols() -> &'static [SymbolId];
pub fn symbol(name: &str) -> Option<SymbolId>;
pub fn initial_globals() -> &'static [Global];
pub fn is_protected(name: &[u16]) -> bool;

pub mod v2 {
    pub const PROFILE: &str = "locked-realm-bootstrap-v2";
    pub fn objects() -> &'static [super::Id];
    pub fn intrinsic(name: &str) -> Option<super::Id>;
    pub fn object(id: super::Id) -> &'static super::Object;
    pub fn own_string(id: super::Id, key: &[u16]) -> Option<&'static super::OwnProperty>;
    pub fn own_symbol(id: super::Id, key: super::SymbolId) -> Option<&'static super::OwnProperty>;
    pub fn symbols() -> &'static [super::SymbolId];
    pub fn symbol(name: &str) -> Option<super::SymbolId>;
    pub fn initial_globals() -> &'static [super::Global];
    pub fn is_protected(name: &[u16]) -> bool;
}
```

The package-root functions are the v1 API used by existing VM and wire readers.
Only the explicit v2 module selects v2.
An identity appearing in both views has the same Id and name in both, including
under Rust equality and hashing.
The view selects the descriptor and dispatch metadata for that identity.
Each view's `object`, `own_string` and `own_symbol` require an Id admitted by
that view. They panic on misuse with an Id exclusive to another view.
Decode untrusted names through the selected view's fallible `intrinsic` lookup;
keep that selection for descriptor lookup, dispatch and global installation.
Symbols have the same identities and ordered table in both views.

Native dispatch is selected by profile and canonical identity.
ThrowTypeError is a present internal method, preserving IsCallable or IsConstructor.
The VM implements calls, constructor semantics, prototype walking, edge charging, and
getter dispatch with the original receiver. It also implements required primordial
internal methods and slots. In this slice `Array.prototype` has Array internal
methods and length zero, `Object.prototype` has an immutable null prototype, and
`Function.prototype` is callable and returns undefined.

## Requirements

- **INTRINSIC-ID-1** — Enumerate exactly the objects below, once each, sorted
  lexicographically by canonical name as ASCII bytes. Lookup is exact and the
  canonical names and profile label are stable reference labels.
  Rust discriminants, positions, and addresses are implementation details.
  Object identity is scoped to the isolate.
  The VM can persist references to these objects as validated canonical identities
  without allocating or storing point records for the objects themselves.
  Compartment references, per-compartment constructors, and endowments occupy separate
  identity domains.
- **INTRINSIC-SHAPE-1** — Use the ordered complete own descriptors, prototypes
  and call/construct policies below. Lookup considers only own descriptors.
  String queries compare exact UTF-16 code units, including misses with unpaired
  surrogates. Symbol queries use Symbol identity independently of string keys.
  Preserve ECMAScript own-key partition order. A query invokes no guest code,
  reads no VM state, and allocates no guest object.
- **INTRINSIC-CLOSED-1** — All listed objects are nonextensible. All own
  descriptors are nonconfigurable and all data descriptors nonwritable.
  Prototype paths terminate at null. Every prototype, object data value and
  defined accessor targets a manifest identity. Descriptor cycles are allowed.
  These canonical objects certify transitive freezing of the graph visited by native
  harden and can be treated as terminals during traversal.
  The certificate never extends to runtime objects by inheritance, even if
  those objects are shallow frozen. Instance internal mutability follows the
  realm contract.
- **INTRINSIC-SYMBOL-1** — Exactly the ECMA-262 2025 Table 1 symbols appear,
  in this order: `asyncIterator`, `hasInstance`, `isConcatSpreadable`,
  `iterator`, `match`, `matchAll`, `replace`, `search`, `species`,
  `split`, `toPrimitive`, `toStringTag`, `unscopables`.
  These are exact case-sensitive names. Guest descriptions prepend `Symbol.`.
  Each corresponding own string data property on `Symbol` holds that canonical
  symbol. The VM supplies the registry and fresh symbols in disjoint identity
  domains and retains registered and fresh identity across checkpoint reopening.
- **INTRINSIC-GLOBALS-1** — Return the ordered initial binding recipes below.
  All have all three flags false. `is_protected` compares exact UTF-16
  against their names plus `eval` and `Function`.
  The VM resolves `CompartmentGlobal` to each compartment's own global and
  `CompartmentConstructor` to its distinct frozen constructor.
  Its prototype is `Function.prototype`, and its own descriptors in order are
  length 0, name "Compartment", and prototype referencing `Compartment.prototype`,
  all with all three flags false. Its [[Call]] throws TypeError and [[Construct]]
  follows the realm decision. The VM validates endowment shape, name and authority
  before staging.
- **INTRINSIC-AUTHORITY-1** — Canonical entries and recipes carry no particular
  compartment, program or source grant. Shared `Compartment.prototype` lacks
  an own constructor and exposes only its evaluate method and globalThis accessor.
  Both call paths require the genuine compartment receiver to get authority.
  Function and async function prototype constructor edges lead to distinct inert
  canonical functions whose [[Call]] and [[Construct]] throw TypeError.
  Neither is installed as an initial global. Shared harden and lockdown dispatch
  under the realm contract. Runtime compilation is outside this profile.
- **INTRINSIC-LIBRARY-1** — The installation includes the staged String, Array, Iterator,
  Function and Promise entries below. This unit provides their metadata. The VM
  owns and verifies dispatch, primitive boxing and the corresponding internal slots.
  The [Script library integration registry](../registries/script-bindings-and-operators.md)
  and the [synchronous iterator registry](../registries/script-iterators.md)
  define the execution obligations at these native call sites.
  Resolve and reject use the ECMAScript static methods' constructor receiver and
  capability semantics, including resolve's same-constructor Promise identity path.

## Version 2 shape

A dash in the prototype column means null. Every property has enumerable and
configurable false; data properties have writable false.
Unmarked rows have both dispatch slots absent.
`ctor(n)` has Native call and construct; `new(n)` has ThrowTypeError call and
Native construct. Both prepend own length n and name matching the object's name.
`fn(n, "name")` has Native call and Absent construct and prepends the specified
length and name. `inert(n, "name")` uses the same metadata with ThrowTypeError
in both dispatch slots.
Numbers in the table are binary64 Numbers, quoted values guest strings, and
other property values canonical object references.

Each method `m/n` is a data property containing function `owner.m`
with length n and name m. For symbol method `@s/n` use
`owner[@@s]` and function name `[Symbol.s]`.
`get k` is an accessor with an absent setter and getter `owner.get k` of
length 0, named `get k`. For `get @s` use identity `owner.get [@@s]`
and name `get [Symbol.s]`. In each case the function is callable,
nonconstructible, has prototype `Function.prototype`, and has only its own
length and name in that order.
`get/set k` adds a length-one setter with identity `owner.set k` and name `set k`
to the named getter descriptor. For `get/set @s` use setter identity
`owner.set [@@s]` and name `set [Symbol.s]`. Setters have the same dispatch,
prototype and own-key shape as getters.
`@s=value` is a Symbol-keyed data property.

| Identity and policy | Prototype | Own descriptors after metadata |
| --- | --- | --- |
| Object.prototype | — | constructor=Object, hasOwnProperty/1, isPrototypeOf/1, propertyIsEnumerable/1, toLocaleString/0, toString/0, valueOf/0 |
| Function.prototype fn(0, "") | Object.prototype | arguments and caller accessors (each getter and setter = ThrowTypeError), constructor=InertFunction, apply/2, bind/1, call/1, toString/0, @hasInstance/1 |
| ThrowTypeError | Function.prototype | ThrowTypeError call, Absent construct, length=0, name="" |
| InertFunction inert(1, "Function") | Function.prototype | prototype=Function.prototype |
| InertAsyncFunction inert(1, "AsyncFunction") | InertFunction | prototype=AsyncFunction.prototype |
| AsyncFunction.prototype | Function.prototype | constructor=InertAsyncFunction, @toStringTag="AsyncFunction" |
| Object ctor(1) | Function.prototype | prototype=Object.prototype, create/2, defineProperty/3, freeze/1, getOwnPropertyDescriptor/2, getPrototypeOf/1, isExtensible/1, isFrozen/1, keys/1, preventExtensions/1, setPrototypeOf/2 |
| Reflect | Object.prototype | ownKeys/1, @toStringTag="Reflect" |
| Array ctor(1) | Function.prototype | prototype=Array.prototype |
| Array.prototype | Object.prototype | length=0, constructor=Array, entries/0, join/1, keys/0, map/1, values/0, @iterator=Array.prototype.values |
| ArrayIteratorPrototype | Iterator.prototype | next/0, @toStringTag="Array Iterator" |
| Iterator new(0) | Function.prototype | prototype=Iterator.prototype |
| Iterator.prototype | Object.prototype | get/set constructor, @iterator/0, get/set @toStringTag |
| Map new(0) | Function.prototype | prototype=Map.prototype |
| Map.prototype | Object.prototype | constructor=Map, delete/1, get/1, has/1, set/2, get size, @toStringTag="Map" |
| ArrayBuffer new(1) | Function.prototype | prototype=ArrayBuffer.prototype |
| ArrayBuffer.prototype | Object.prototype | constructor=ArrayBuffer, get byteLength, @toStringTag="ArrayBuffer" |
| TypedArray inert(0, "TypedArray") | Function.prototype | prototype=TypedArray.prototype |
| TypedArray.prototype | Object.prototype | constructor=TypedArray, get buffer, get byteLength, get byteOffset, get length, subarray/2, get @toStringTag |
| Uint8Array new(3) | TypedArray | prototype=Uint8Array.prototype, BYTES_PER_ELEMENT=1 |
| Uint8Array.prototype | TypedArray.prototype | constructor=Uint8Array, BYTES_PER_ELEMENT=1 |
| Symbol ctor(0), with ThrowTypeError construct | Function.prototype | prototype=Symbol.prototype, for/1, keyFor/1, then all well-known symbol string properties in symbol enumeration order |
| Symbol.prototype | Object.prototype | constructor=Symbol, get description, toString/0, valueOf/0, @toPrimitive/1, @toStringTag="Symbol" |
| Promise new(1) | Function.prototype | prototype=Promise.prototype, all/1, reject/1, resolve/1, get @species |
| Promise.prototype | Object.prototype | constructor=Promise, then/2, @toStringTag="Promise" |
| String ctor(1) | Function.prototype | prototype=String.prototype |
| String.prototype | Object.prototype | length=0, constructor=String, toString/0, valueOf/0 |
| Error ctor(1) | Function.prototype | prototype=Error.prototype |
| Error.prototype | Object.prototype | constructor=Error, message="", name="Error", toString/0 |
| each native Error X ctor(1) | Error | prototype=X.prototype |
| each native Error X.prototype | Error.prototype | constructor=X, message="", name="X" (substitute X) |
| AggregateError ctor(2) | Error | prototype=AggregateError.prototype |
| AggregateError.prototype | Error.prototype | constructor=AggregateError, message="", name="AggregateError" |
| Compartment.prototype | Object.prototype | evaluate/1, get globalThis |
| harden fn(1, "harden") | Function.prototype | — |
| lockdown fn(0, "lockdown") | Function.prototype | — |

The native Error expansion uses X = EvalError, RangeError, ReferenceError,
SyntaxError, TypeError, URIError. Method and getter identities are part of the
enumerated object set.
`ArrayIteratorPrototype` names ECMAScript's %ArrayIteratorPrototype%.
It has no own constructor or Symbol.iterator descriptor.
`Iterator.prototype.constructor` gets the same Iterator identity as the initial
global, and its Symbol.toStringTag getter returns "Iterator".
Their setters use ECMAScript's SetterThatIgnoresPrototypeProperties on the original
receiver, with `Iterator.prototype` as the home object.
Calling Iterator or constructing it with Iterator as newTarget throws TypeError.
A different newTarget uses the standard OrdinaryCreateFromConstructor operation
with `Iterator.prototype` as the default.
`Iterator.prototype[@@iterator]` returns its receiver unchanged.

This revision stages the Array native iterator providers, generic borrowing of
Array methods, the Iterator entries above and Promise.all, Promise.reject and
Promise.resolve.
Iterator.from, iterator helpers, Array unscopables, native String, TypedArray and
keyed-collection iterator providers, and additional Promise operations are pending
release work. The staged graph has no descriptors or identities for those additions.
The default Array protocol uses the values function's existing identity. The
shared iterator identity method is a separate function.

The initial globals in order are `globalThis`, `Infinity`, `NaN`, `undefined`,
`AggregateError`, `Array`, `ArrayBuffer`, `Compartment`, `Error`,
`EvalError`, `Iterator`, `Map`, `Object`, `Promise`, `RangeError`, `ReferenceError`,
`Reflect`, `String`, `Symbol`, `SyntaxError`, `TypeError`, `Uint8Array`, `URIError`,
`harden`, and `lockdown`.
`Infinity` is NumberBits(0x7ff0000000000000), `NaN` is
NumberBits(0x7ff8000000000000), and `undefined` is Undefined.
`globalThis` is CompartmentGlobal and `Compartment` is CompartmentConstructor.
The remaining entries are Object values with matching canonical names.

## Version 1 shape

Derive the complete v1 view from the v2 table with these precise changes:

- Array.prototype has only length, constructor, join and map, in that order.
  Drop the entries, keys and values function identities and the Symbol.iterator
  alias descriptor.
- Drop ArrayIteratorPrototype, Iterator and Iterator.prototype, including their
  method and accessor function identities.
- Promise has only length, name, prototype and the Symbol.species accessor,
  in that order. Drop the all, reject and resolve function identities.
- Remove Iterator from the global recipe list and protected names.

All other rows, references, dispatch policies, ordering, symbols and recipes follow
the v2 table. The existing checkpoint reference tag and name format are
profile-specific as defined in the [heap registry](../registries/heap-point-records.md).
The v1 reader rejects v2-only names in every field that holds a canonical reference.
V2 may reuse the spelling of a shared canonical reference but must use its own
enclosing profile tuple. Existing readers reject artifacts and checkpoints carrying
the v2 execution tuple. A v2 reader cannot treat a v1 checkpoint as a v2 checkpoint.

## Vectors

Apply the vectors below to v2 unless they explicitly compare the two views.


- **INTRINSIC-ID-1** — `Object.prototype`, `Map.prototype.get`,
  `Promise.get [@@species]`, `ArrayIteratorPrototype.next`, and
  `TypedArray.prototype.get byteLength` each resolve,
  round-trip through name, and occur once in the sorted enumeration.
  `Reflect.OwnKeys`, `Map.Prototype`, and `Compartment` resolve to None.
  The Map recipe and the Map prototype constructor descriptor refer to the same ID.
  The Array Symbol.iterator descriptor refers to the values ID, and
  `Array.prototype[@@iterator]` resolves to None as a canonical name.
- **INTRINSIC-SHAPE-1** — The Uint8Array constructor's chain continues via
  TypedArray, Function.prototype, and Object.prototype to null. Uint8Array.prototype
  continues via TypedArray.prototype and Object.prototype to null.
  Own lookup for subarray on Uint8Array.prototype misses and on TypedArray.prototype
  yields `TypedArray.prototype.subarray` with length 2.
  Promise's symbol species yields the accessor with getter
  `Promise.get [@@species]` and absent setter.
  The strings "Symbol.species" and the single code unit 0xd800 both miss.
  Promise's own keys in order are length, name, prototype, all, reject, resolve,
  then the species symbol. The three static methods have distinct callable,
  nonconstructible IDs with prototype Function.prototype and only length 1 and
  their matching names as own properties.
  Promise.prototype's own keys are string constructor, string then, symbol toStringTag.
  ArrayIteratorPrototype has prototype Iterator.prototype and its only own keys are
  next and Symbol.toStringTag in that order. The tag is "Array Iterator".
  Iterator.prototype has prototype Object.prototype and own keys constructor,
  Symbol.iterator and Symbol.toStringTag, in order. Constructor and Symbol.toStringTag
  have distinct getter and setter IDs, each callable and nonconstructible, with
  Function.prototype as prototype. Getters have length zero and setters length one.
  The iterator identity method and ArrayIteratorPrototype.next both have length zero,
  are callable and nonconstructible, and have prototype Function.prototype.
  Iterator's own keys are length, name and prototype, with length zero, name "Iterator"
  and prototype property Iterator.prototype. Iterator has a throwing call and
  native construct slot.
  Map has length 0, throwing call and native construct.
  Symbol has native call and throwing construct. The Function.prototype arguments and
  caller descriptors both expose the same ThrowTypeError ID in both accessor slots.
- **INTRINSIC-CLOSED-1** — Inspect every enumerated object and its flags.
  Walk every prototype chain to null without repeats and verify that every
  prototype, object data or accessor edge points to an enumerated object.
  Walk all edges from Promise with a visited set and observe the cycle through
  Promise.prototype.constructor. Visit the Symbol description getter by
  walking from Symbol.prototype without executing a call.
- **INTRINSIC-SYMBOL-1** — Check the exact symbol enumeration and name lookup.
  Iterator and toStringTag have distinct IDs; the inputs `Iterator`,
  `Symbol.iterator`, and `dispose` are absent.
  The string properties iterator and toStringTag on Symbol each hold their
  canonical Symbol value and all three flags are false.
- **INTRINSIC-GLOBALS-1** — Compare the entire ordered binding list and
  its flags. globalThis and Compartment have their distinct recipe variants.
  Map and Iterator are their canonical IDs and NaN has the prescribed bits.
  Every initial global plus eval and Function passes the protected check.
  Eval, __proto__, map and the code units of Map with a trailing space fail it.
  Neither eval nor Function has an initial recipe.
- **INTRINSIC-AUTHORITY-1** — Compartment.prototype has exactly the own
  string keys evaluate and globalThis, in order. Their method and getter have
  length 1 and 0 respectively. Both have native call and absent construct.
  The function and async function prototype constructor descriptors refer to
  distinct inert IDs, each with ThrowTypeError in both dispatch slots.
- **INTRINSIC-LIBRARY-1** — String has own string keys length, name, prototype,
  in order, with values 1, "String", and String.prototype. String.prototype has
  own string keys length, constructor, toString, valueOf, in order. Its length is
  0 and its constructor resolves to the same String ID as the initial global.
  Array.prototype has own string keys length, constructor, entries, join, keys, map
  and values, in order, followed by Symbol.iterator.
  Entries, keys and values are distinct length-zero callable, nonconstructible IDs
  with own length and name and with prototype Function.prototype.
  The Array Symbol.iterator alias names the same function object as values.
  The Iterator.prototype Symbol.iterator method has its own ID and name
  "[Symbol.iterator]". ArrayIteratorPrototype inherits that method.
  Join, map, call and the hasInstance method each have length 1. Both String
  methods have length 0. All six resolve to distinct callable,
  nonconstructible IDs with prototype Function.prototype and own keys length,
  name, in order. Each function name is its property name except hasInstance,
  which is "[Symbol.hasInstance]". The string key "Symbol.hasInstance" misses
  on Function.prototype. All descriptors in these shapes have all flags false,
  and all canonical objects in these shapes are nonextensible.

- **INTRINSIC-ID-1** — Compare the exact two profile labels. Resolve shared
  Array.prototype, Promise, Array.prototype.map and Promise.get [@@species] in
  both views and compare their IDs and names. The enumeration difference consists
  of exactly the identities introduced by the v2 rows, with each list independently
  sorted. V1 rejects each newly introduced identity, including
  ArrayIteratorPrototype.next, Iterator.prototype.get constructor and Promise.all.
  Both views still reject the Array alias spelling as a canonical ID.
- **INTRINSIC-SHAPE-1** — Compare the v1 and v2 descriptors for the same Array.prototype
  and Promise IDs. Check the exact v1 ordered own-key sequences above. V1 misses
  Array's iterator symbol and Promise's all, reject and resolve strings.
  Both versions have the same Promise species getter ID.
- **INTRINSIC-CLOSED-1** — Check graph closure and freezing independently in v1 and
  v2. No v1 edge reaches a v2-only identity.
- **INTRINSIC-GLOBALS-1** — The v2 sequence adds only Iterator between EvalError
  and Map. V1 omits its binding and returns false for its protected-name query.
  V2 protects Iterator and both views miss lowercase iterator.
- **INTRINSIC-LIBRARY-1** — When v2 is wired into an execution profile, traverse
  from a fresh Array iterator to ArrayIteratorPrototype and Iterator.prototype.
  Its inherited constructor resolves to the initial Iterator global, its inherited
  identity method returns the original iterator, and its tag is "Array Iterator".
  The inherited constructor and tag setters preserve the home descriptors when
  invoked on a derived receiver. A v1 execution and checkpoint reopen cannot
  resolve the new globals, descriptors or canonical IDs through the new view.

## Decisions

- [Intrinsic manifest and VM boundary](../decisions/intrinsic-manifest-interface.md)
  assigns canonical metadata to this unit and dispatch and authority to the VM.
- [Realm capabilities](../decisions/realm-capabilities.md)
  defines the confinement and deterministic behavior of the eventual release profile.

## Open questions

None for the bootstrap graph. See the release inventory for remaining profile work.

## Sources

- hardenedjs
- ses-compartment-model
- ecma262
- ecma262-realm
- ecma262-integrity

The staged library operations use the ECMAScript 2025 clauses for
[String objects](https://262.ecma-international.org/16.0/#sec-string-objects),
[String exotic objects](https://262.ecma-international.org/16.0/#sec-string-exotic-objects),
[Function.prototype.call](https://262.ecma-international.org/16.0/#sec-function.prototype.call),
[Function.prototype [ @@hasInstance ]](https://262.ecma-international.org/16.0/#sec-function.prototype-@@hasinstance),
[Array.prototype.join](https://262.ecma-international.org/16.0/#sec-array.prototype.join)
[Array.prototype.map](https://262.ecma-international.org/16.0/#sec-array.prototype.map),
[Array iterator objects](https://262.ecma-international.org/16.0/#sec-array-iterator-objects),
[Iterator constructor](https://262.ecma-international.org/16.0/#sec-iterator-constructor),
[Iterator prototype](https://262.ecma-international.org/16.0/#sec-properties-of-the-iterator-prototype-object),
[Promise.all](https://262.ecma-international.org/16.0/#sec-promise.all),
[Promise.reject](https://262.ecma-international.org/16.0/#sec-promise.reject),
and [Promise.resolve](https://262.ecma-international.org/16.0/#sec-promise.resolve).
