---
id: language
kind: behaviour
prefix: LANG
depends: []
---

# Strict JavaScript language

## Contract

PigIron targets the strict variant of ECMAScript 2025 (16th edition) for Hardened JavaScript.
The source records `ecma262` and `hardenedjs` govern language semantics and the
execution environment respectively.
PigIron entry points select strict semantics for a whole compilation unit, including nested functions.
ECMAScript governs the meaning of admitted programs, including conversions, evaluation order,
prototype lookup, variable lifetime, and completion propagation.
Availability of host endowments and the state of the intrinsic graph come from the runtime
contract.

The following declaration describes the source admission outcomes.
The language semantics apply to the admitted unit after the AOT and runtime gates.

```ts
export type StrictScriptAdmission =
  | { readonly kind: 'admitted'; readonly profile: string }
  | { readonly kind: 'syntax-error' }
  | { readonly kind: 'unsupported-profile-feature' }
  | { readonly kind: 'source-limit' };
```

The release supports the ECMAScript 2025 Script grammar and standard built-in library
under strict semantics, subject to the documented deterministic and authority boundaries in
the [realm decision](../decisions/realm-capabilities.md).
Admitted features include ASI, full Unicode identifiers and UTF-16 strings, arrow functions,
lexical and variable declarations, classes, generators,
[ordinary strict `arguments`](arguments-object.md), iteration,
Promises and async functions, Arrays, boxed primitives, Map, Set, WeakMap, WeakSet,
Symbols and [BigInt](bigint-integration-roadmap.md), regular expressions, and unshared
ArrayBuffers and typed arrays.
[FinalizationRegistry](finalization-registry.md) is required for the release and its
admission is pending.
The [artifact decision](../decisions/aot-artifact.md) distinguishes these release requirements
from the implementation milestones.

Modules and dynamic import, compilation from guest strings during execution, and additional
hosts are deferred.
A future metered runtime compilation profile must specify authorization and fuel accounting.

The [initial strict parse slice](../registries/strict-parse-slice.md) exercises early-error
classification before full source lowering is available.
The [arrow slice](../registries/script-arrows.md) specifies admitted ordinary and async
arrow forms and their persistent lexical receiver and arguments behavior.
The [binding-pattern registry](../registries/script-binding-patterns.md) specifies declaration,
for-of, catch and formal binding initialization for its development profile.
The [for-in registry](../registries/script-for-in.md) specifies strict synchronous property
enumeration, loop bindings and persistent cursor state for profile 11.
The [boxed scalar registry](../registries/script-boxed-scalars.md) specifies
Number and Boolean constructor, prototype and persistent wrapper behavior for profile 23.
The [durable Set registry](../registries/script-durable-set.md) specifies profile 24
construction, membership, iteration and persistence.
The [Set composition registry](../registries/script-set-composition.md) adds
the seven ECMAScript 2025 composition methods in profile 25.
The [Native Errors registry](../registries/script-native-errors.md) adds profile 26
construction, cause installation, canonical Error identity and persistence.

## Requirements

- **LANG-PROFILE-1** — Publish the supported lexical grammar, syntax, runtime features, and
  limitations under a named language profile.
  Accept a source unit only after parsing and strict early-error checking for the whole unit.
  Reject excluded forms before producing an executable artifact.
  Distinguish an excluded feature, a syntax or early error, and an admitted operation giving rise
  to a runtime abrupt completion.
- **LANG-BINDINGS-1** — Use ECMAScript environment records and binding rules for admitted forms.
  Preserve lexical shadowing, temporal dead zones, declaration instantiation, and the distinction
  between mutable and immutable bindings.
  A resolved lexical binding and an own property of the compartment global object have their
  respective ECMAScript lifetimes and visibility.
  Preserve the distinction between global lexical bindings and Script `var` or function
  bindings backed by the global object record.
  At Script top level, `this` is the target compartment's global-this value.
- **LANG-FUNCTIONS-1** — Create a fresh function identity on each evaluation that creates a
  function object.
  Capture lexical bindings by reference and preserve aliasing between closures.
  Bind ordinary-call parameters and the strict receiver according to the kind of call.
  Evaluate the callee, receiver, and arguments in ECMAScript order.
- **LANG-OBJECTS-1** — Preserve identity and prototype-based property access for admitted objects.
  Perform strict writes using the receiver's applicable ECMAScript internal methods,
  including descriptor constraints and the language consequences of freezing.
  Retain the provenance of intrinsic prototypes under the applicable runtime contract.
- **LANG-MAP-1** — Provide the native Map constructor, iterable initialization and standard
  Map methods, accessors and iterators.
  Use the approved shared Map constructor, prototype, methods, and accessor for fresh and
  restored Maps within an isolate.
  Apply the ECMAScript Map receiver checks, return values, and SameValueZero semantics in
  source record `ecma262-map`, including identity-based object and function keys.
  The persistence contract governs the storage representation and cold resolution of Map data.
- **LANG-SET-1** — Provide the native Set constructor, iterable initialization,
  standard methods, accessors and iterators using shared intrinsics.
  Apply the receiver, SameValueZero, live traversal and return semantics of
  `ecma262-set`. The [Set persistence contract](persistent-set.md) governs durable
  state and point resolution. Profile 24 admits the core. Profile 25 additionally
  admits composition, including the observable set-like argument protocol.
- **LANG-WEAK-1** — Provide WeakMap and WeakSet with ECMAScript receiver checks,
  key admissibility, identity comparison, and ephemeron semantics.
  The deterministic profile omits WeakRef.
  The [heap contract](heap.md) defines restart and reclamation behavior.
  [FinalizationRegistry](finalization-registry.md) defines the separate release
  requirements for finalization and cleanup jobs.
- **LANG-ARRAY-1** — Preserve Array exotic length, indexed property semantics, and observable
  property order and descriptors.
  Preserve holes and inherited indexed properties separately from own `undefined` values.
  Snapshot and restore preserve identity, sparsity and length.
- **LANG-BINARY-1** — Use ECMAScript byte conversion and integer-indexed lookup and assignment
  for Uint8Array and other admitted typed-array operations.
  Preserve view identity, buffer identity, offsets, lengths, shared byte regions and independent
  copies through snapshot and restore, including detachment, resizability
  and current byte lengths where applicable.
- **LANG-ASYNC-1** — Preserve Promise and async-function semantics for admitted operations.
  Call Promise executors synchronously, resolve thenables and run reactions in ECMAScript order
  under the deterministic delivery scheduler.
  An async function propagates return values and throws through its Promise, and `await`
  resumes through jobs even when its operand is already fulfilled.
  At a committed checkpoint preserve pending settlement, registered reactions and
  suspended work along with the lexical, operand and abrupt-completion state needed to
  resume. Preserve runnable job order and remaining fuel in any supported private
  mid-delivery capture. The [heap contract](heap.md) defines both boundaries.
- **LANG-VALUES-1** — Give each admitted primitive and operator the corresponding ECMAScript
  semantics, including `Number` signed zero, infinities, and NaN, strict equality, truthiness, and
  admitted coercions.
  Preserve ordinary wrapping and unwrapping of primitives, property-key conversion and
  standard error prototype identity.
- **LANG-COMPLETION-1** — Preserve ECMAScript normal and abrupt completion behavior for admitted
  constructs, including the distinction between an empty completion and the JavaScript value
  `undefined`.
  Propagate the thrown value and retain side effects already performed according to evaluation order.
  Transfer out of lexical scopes on abrupt exits without changing the bindings retained by closures.

## Vectors

| Requirement | Source or setup | Observable result |
| --- | --- | --- |
| LANG-PROFILE-1 | Compile `with ({}) {}`, `let n = 010;`, and `let x; let x;`. Request the Module goal and try a static import declaration in a Script. | The first three and the Script import fail strict syntax or early-error checks. The Module goal is unsupported. None publishes an executable artifact. |
| LANG-PROFILE-1 | Run `function f(x) { x = 9; return arguments[0]; } f(2);`. | Strict unmapped arguments preserve the original argument value `2`. |
| LANG-PROFILE-1 | Compile `let x = 0\nfor (const n of [1, 2].map(v => v * 2)) x += n\nx`, with each `\n` written as a line terminator. | ASI, arrow functions, and iteration are admitted. The result is `6`. |
| LANG-BINDINGS-1 | Run `let n = 1; { let n = 2; n = 3; } n;`. Separately run `let n = 1; { n; let n = 2; }` and `const n = 1; n = 2;`. | The first returns `1`. The second throws a `ReferenceError` due to the inner binding. The third throws a `TypeError` on assignment. |
| LANG-BINDINGS-1 | Evaluate `let lexical = 3; globalThis.visible = 4;`, then evaluate `lexical + globalThis.visible;` in the same compartment. Probe the global object's own properties. | The second evaluation returns `7`. The global object owns `visible` and the lexical declaration creates no global object property. |
| LANG-FUNCTIONS-1 | Run `function make() { let n = 0; return { inc: function () { n = n + 1; return n; }, read: function () { return n; } }; } let a = make(); let b = make(); a.inc(); a.read() * 10 + b.read();`. Separately call a function returning `this` as an ordinary bare reference and as an object property. | The closure example returns `10`. The bare call receives `undefined`. The property call receives the object. |
| LANG-OBJECTS-1 | Read `({}).toString` from an ordinary object in a compartment with its provisioned standard prototypes. Deep-harden an object with an own data property and then attempt to assign that property. | The inherited value has the identity of the provisioned prototype's method. The strict write throws a `TypeError` and preserves the property's value. |
| LANG-MAP-1 | Evaluate `let m = new Map(); let k = {}; m.set(k, 1); m.set(-0, 2); m.set(NaN, 3); m.get(k) === 1 && !m.has({}) && m.get(0) === 2 && m.get(0 / 0) === 3 && m.size === 3 && m.delete(k) && !m.has(k) && m.size === 2;`. In a separate evaluation call a bare reference to `m.get`. | The first result is `true`. The bare call throws a `TypeError` for the invalid receiver. |
| LANG-MAP-1 | Run `let n = 0; const entries = { get [Symbol.iterator]() { n++; return function () { return [[0, 7]].values(); }; } }; const m = new Map(entries); n === 1 && m.get(0) === 7;`. Separately run `Map();`. | The first result is `true`. Calling without `new` throws `TypeError`. |
| LANG-MAP-1 | Consume the first entry of a Map iterator, keep it and its Map reachable, and reopen. Delete an unvisited entry and insert a new one before continuing the iterator. | The iterator resumes at its original cursor, skips the deletion, and visits the appended entry in ECMAScript order. |
| LANG-OBJECTS-1 | Run `let o = {}; let n = 0; Object(o, n = 1) === o && new Object(o) === o && n === 1 && Object() !== Object() && Object.getPrototypeOf(new Object(null)) === Object.prototype && Object.getPrototypeOf(Object(undefined)) === Object.prototype;`. | The result is `true`. The second argument is evaluated for its effects. |
| LANG-VALUES-1 | Run `const x = Object(1); Object.getPrototypeOf(x) === Number.prototype && x.valueOf() === 1 && Object.prototype.valueOf.call(1).valueOf() === 1;`. | The result is `true` and the wrappers have ordinary object identity. |
| LANG-WEAK-1 | Use an object and an unregistered symbol as weak keys. Try a registered symbol with WeakMap.prototype.set and WeakSet.prototype.add. Inspect the initial binding for WeakRef. | The object and unregistered symbol are accepted by identity. The registered symbol produces TypeError in each insertion. WeakRef is absent. |
| LANG-ARRAY-1 | Set `let a = [, undefined, 3];` and retain it across restart. Then inspect `a.length`, `Object.hasOwn(a, "0")`, and `Object.hasOwn(a, "1")`; also shrink and re-extend its length. | The original length is `3`, index 0 is a hole and index 1 is an own property. Re-extending after truncation does not restore the removed element. |
| LANG-ARRAY-1 | Use a custom prototype with an indexed property and an Array with a hole at that index. Separately try to truncate an Array past a nonconfigurable index. | The hole reads through the prototype and creates no own property. The failed truncation preserves the nonconfigurable index, sets length according to ECMAScript partial-shrink behavior and throws `TypeError` in strict mode. |
| LANG-BINARY-1 | Retain a buffer, two overlapping views and an independent copy from one view. Reopen, write `258` to the shared region through one view and access it through the other. Check their `buffer` identities, offsets and lengths. | The other view reads `2`, the copy keeps its earlier bytes, and both views still reference the original buffer. |
| LANG-BINARY-1 | Construct a Uint8Array from an Array whose index getter shrinks the Array and returns an object with an observable numeric conversion. | The standard internal iterator stops at the shortened length. Conversion runs after collecting the remaining input values, and the result contains the converted byte. |
| LANG-BINARY-1 | Write through the original receiver at an out-of-range canonical numeric index, with a value whose numeric conversion increments a counter. Separately write the string key `"01"`. | The out-of-range write performs conversion and creates no property. The noncanonical numeric string follows ordinary property rules. |
| LANG-BINARY-1 | In an empty compartment, catch the error from `new Uint8Array(-1)` and inspect its name and prototype. Repeat with `new ArrayBuffer(-1)` in another compartment. | Each error is a RangeError with the same frozen intrinsic prototype. The prototype and constructor are shared and match `RangeError.prototype` and `RangeError` in both compartments. |
| LANG-ASYNC-1 | Resolve a Promise twice, with a thenable as the first input. The thenable's `then` resolves once and then throws. Attach two ordered reactions. In a second case, checkpoint a pending Promise, both of its resolving functions and pre-registered reactions, then use the restored resolving functions in the same order. | The thenable getter runs during the first resolve, while the captured method runs in a later job. The first settlement wins despite the throw. Reactions run in registration order. Values, resolver aliases and job order agree with uninterrupted execution. |
| LANG-ASYNC-1 | Call an async function that appends `"s"`, awaits `0`, and appends `"a"`. Its caller immediately appends `"c"`, then registers a reaction on the function's result Promise. | The synchronous prefix and caller leave the trace `"sc"` before draining. The result reaction sees `"sca"`. |
| LANG-ASYNC-1 | Await a retained pending Promise inside a `finally` entered by a `return`. Reopen before settling the Promise, then settle it. Also repeat with a rejection from the awaited Promise. | The resumed finally runs once. Fulfillment preserves the earlier return, while rejection replaces it. |
| LANG-ASYNC-1 | Add a `constructor` own getter to a native Promise that returns a Number. Invoke its admitted `then` method. | The getter runs and `then` throws a catchable `TypeError` before registering the reaction. |
| LANG-ASYNC-1 | Run `Promise.all([Promise.resolve(1), 2]).then(values => values[0] + values[1]);` and observe the settlement after draining jobs. | The returned Promise fulfills with `3`. |
| LANG-VALUES-1 | Evaluate `1 / -0;`, `(0 / 0) === (0 / 0);`, and `if ("") { 1; } else { 2; }`. | Results are negative infinity, `false`, and `2`. |
| LANG-COMPLETION-1 | Evaluate `7; let n = 1;` and `7; if (false) { 1; }` in separate script evaluations. Then run `try { globalThis.n = 1; throw "stop"; globalThis.n = 2; } catch (error) { error === "stop" && globalThis.n === 1; }`. | The first two completions are `7` and `undefined` respectively. The third yields `true` by observing the thrown value and earlier write inside the same turn. |
| LANG-COMPLETION-1 | Evaluate `function f() { try { return 1; } finally { return 2; } } f();`. | The finally completion supersedes the earlier return and evaluation yields `2`. |

## Decisions

The [synchronous iterator registry](../registries/script-iterators.md) describes observable
ordering and authority for strict `for...of` and `Promise.all`.

- [aot-artifact](../decisions/aot-artifact.md) tracks the profile identity and the boundary
  between the declared language surface and compiled artifacts.

## Open questions

- Which later profile will define module linking and authorize metered runtime compilation?
