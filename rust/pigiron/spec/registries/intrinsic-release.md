# Strict-core-v1 intrinsic inventory

The release graph begins with all standard ECMAScript 2025 main-body Script
globals allowed by the [realm decision](../decisions/realm-capabilities.md).
Use the named clauses of the edition pinned by [sources.json](../sources.json)
to expand each family into complete ordered own descriptors and immutable
primordial slots.
Recursively include objects reachable through prototypes, data descriptors,
and accessor function references. Add the primordial objects reached by
syntax, directly specified intrinsic lookups, or built-in instances.
Apply the realm decision's omissions and replacements before taking this closure.
The result must be explicitly represented in a release manifest and tested
independently of an implementation. An otherwise unlisted property in a
standard family is pending until its descriptor and behavior have been accounted
for; omission from the bootstrap table is not a release exclusion.

The status column records descriptor coverage in the v2 bootstrap manifest.
Implementation and conformance evidence are separate from descriptor coverage.

| Family | Bootstrap contract | Release obligation |
| --- | --- | --- |
| Global values | globalThis, NaN, Infinity, undefined | Preserve all four and recipe semantics. |
| Global functions | harden and lockdown | Add isFinite, isNaN, parseFloat, parseInt, decodeURI, decodeURIComponent, encodeURI, and encodeURIComponent. Exclude eval. |
| Fundamental objects | Object, Function prototype including call and Symbol.hasInstance, inert constructor, Symbol, and all Error constructor chains | Complete Object reflection and all required aliases, restricted function properties, bound function behavior, Symbol and Error operations. Add Boolean. No dynamic Function global. |
| Numbers and dates | No additional roots | Add Number, BigInt, Math and Date. Use deterministic implementations and the Date/Math omissions below. |
| Text | String constructor and String prototype with toString and valueOf | Complete String constructor and prototype methods; add RegExp, String iterator and RegExp string iterator prototypes. Use deterministic locale-sensitive results. |
| Indexed collections | Array constructor and Array prototype with join, map, keys, values, entries and the Symbol.iterator alias; Array Iterator prototype; Uint8Array and abstract TypedArray chains | Complete Array and TypedArray methods, species accessors, Array unscopables object, and the other concrete typed arrays: Int8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array, BigInt64Array and BigUint64Array. Preserve aliases such as Array.prototype.values and its Symbol.iterator method. |
| Keyed collections | Map and selected accessors/methods | Complete Map, Set, WeakMap and WeakSet, including collection species and iterator prototypes, Symbol.iterator aliases and Set keys/values identity. Preserve ephemeron semantics, independently of wrapper integrity. |
| Finalization | No roots | Add the shared FinalizationRegistry constructor, prototype and standard methods under the [FinalizationRegistry contract](../nodes/finalization-registry.md). Admission remains pending and requires a successor to the locked v33 manifest. |
| Binary data and structured data | ArrayBuffer constructor, prototype and byteLength getter | Complete unshared ArrayBuffer, including its specified resizable, transfer and detached behavior, DataView and JSON. Exclude shared memory. |
| Control abstraction | Promise constructor/species/then/all/reject/resolve, shared Iterator prototype with its identity method and two accessors, Iterator constructor, AsyncFunction prototype and inert constructor | Complete Promise, the iterator family (Iterator, iterator helper, wrapped and for-in iterator prototypes), async iterator and async-from-sync iterator prototypes, generator and async-generator function/object prototype families, and their distinct inert dynamic constructors. Audit language and built-in entry paths into all these graphs. |
| Reflection | Reflect.ownKeys | Complete Reflect and Proxy according to the [guest contract](../nodes/proxy-guest-family.md), including revocation and trap-free native harden rejection. Require [independent qualification](proxy-guest-qualification.md). |
| Compartment authority | Shared compartment prototype and own constructor/global recipes | Implement host and guest creation, exact source grants and receiver-checked operations. Verify shared identities and separate runtime state across persistence. |
| Syntax and native-instance edges | Selected function, String, Array, Uint8Array, ArrayBuffer, Map, Promise and error edges | Audit primitive boxing, including String exotic index and length descriptors, literals, arguments objects, closures, function and iterator instances, dynamically produced native functions, and all native error creation. Record each root even where it is unavailable as a global. |

Resolve all installed property attributes, immutable slots, callable and constructible
behavior, and aliases against the pinned standard baseline and the realm decision.
A proxy, callable closure, Promise resolver, collection iterator, or similar value
created during execution is an instance, even if it has a canonical prototype.
Its slots and authority follow runtime contracts.
Canonical object references within a checkpoint must be validated against the
release profile and resolved without restoring per-object records.

## Explicit release deviations

- Exclude global eval and Function. Use the inert frozen function constructor links for
  ordinary, generator, async and async-generator function prototypes. Direct
  access, aliasing, prototype traversal, and endowments must preserve the exclusion
  of runtime compilation.
- Omit Intl, SharedArrayBuffer, Atomics and WeakRef, including
  paths through aliases or host endowments that would confer those facilities.
  The release has no host API globals, shared memory or ambient entropy.
- Omit Math.random and Date.now. A Date call without new, or construction without
  arguments, throws TypeError. Date parsing and time operations obey the realm
  decision, including UTC local operations.
- ECMAScript implementation-defined and implementation-approximated behavior needs
  an explicit portable choice when observable. In particular, pin deterministic
  implementations for admitted locale and numeric operations and little-endian
  element storage for typed arrays.
- No engine-provided error stack or host error text. Guest error messages and
  standard Error prototype inheritance follow the realm decision.
- The realm decision supplies the native lockdown, harden and compartment shapes
  and authority. ECMAScript and SES provide the language and confinement baselines.
  Where an optional or legacy facility is unsettled, the release inventory must
  record its explicit disposition before the graph is accepted.

## Primary baselines

- [Hardened JavaScript mechanisms](https://hardenedjs.org/#mechanisms)
- [ECMA-262 2025 intrinsic objects](https://262.ecma-international.org/16.0/#sec-well-known-intrinsic-objects)
- [ECMA-262 2025 global object](https://262.ecma-international.org/16.0/#sec-global-object)
- [ECMA-262 2025 ECMAScript standard built-in objects](https://262.ecma-international.org/16.0/#sec-ecmascript-standard-built-in-objects)
- [ECMA-262 2025 ordinary property keys](https://262.ecma-international.org/16.0/#sec-ordinaryownpropertykeys)
- [ECMA-262 2025 SetIntegrityLevel](https://262.ecma-international.org/16.0/#sec-setintegritylevel)
