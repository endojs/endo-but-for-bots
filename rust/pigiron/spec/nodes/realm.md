---
id: realm
kind: behaviour
depends: [language, aot]
---

# Locked Realm and compartments

## Contract

PigIron starts in a locked state before it exposes a compartment to guest code or host
endowments.
A compartment owns a global object, a global lexical environment, and evaluation authority.
Each PigIron isolate uses one Realm and one shared set of hardened ECMAScript intrinsics.
An ECMAScript Realm Record associates an intrinsic table with a global object and global
environment. Creating a fresh ECMAScript Realm creates a fresh set of intrinsic identities.
Hardened JavaScript compartments instead separate globals, lexical environments and
evaluation authority while sharing hardened intrinsic identities. PigIron takes this approach.
Its Script evaluation adaptation selects the target compartment's global environment for
declaration instantiation, global name resolution and top-level `this`.
Intrinsic resolution continues to use the shared Realm.
Creating a compartment allocates its global object, environment and evaluator, with no new
Realm or copy of the primordial graph.
The shared graph grants no authority to evaluate in a particular compartment.
The approved constructor creates compartments.
An individual compartment reference conveys that compartment's global and evaluator authority.
`strict-core-v1` supports host and guest creation and evaluation of admitted
artifacts.
The endowment and authority defaults live in the realm decision alongside the language
surface in the artifact decision.
Separate isolates have separate object identities.
ECMA-262, 16th edition (2025), specifies the object, lexical environment, property, and
function behavior used here.
Hardened JavaScript specifies the confinement and hardening contract.

This logical interface uses the same guest object and value types as the language contract.
Its operations are scoped to the authority represented by a compartment reference.
The source-string form resolves already admitted code.
A future runtime compiler requires a separate profile specifying access control, source
limits and deterministic charging for compilation and verification before execution.

```ts
export interface CompartmentAuthority<GuestObject, GuestValue> {
  readonly globalThis: GuestObject;
  evaluate(source: string): GuestValue;
}

export interface NativeHarden<GuestValue> {
  <Value extends GuestValue>(value: Value): Value;
}
```

## Requirements

- **REALM-LOCKDOWN-1** — Native lockdown.
  The engine MUST install and freeze the approved intrinsic graph before the first guest
  instruction executes.
  The graph includes prototype chains, constructors, methods, accessors, and symbol-keyed
  properties that expose primordial objects through approved globals or language-created values.
  Each compartment's global object and lexical environment retain their own mutable state
  under the compartment's property and binding rules.
  The initialization path MUST tamper-proof the graph before calling any host endowment.
  In `strict-core-v1`, `lockdown()` MUST preserve the existing locked graph and reject
  options.
  Any tamed behavior or intentionally absent intrinsic MUST appear in the supported profile.

- **REALM-COMPARTMENT-1** — Compartment creation and globals.
  Host-created and guest-created compartments MUST start locked.
  A guest-created compartment MUST start with an empty admission table.
  Each compartment MUST get its own global object and global lexical environment.
  Top-level lexical declarations MUST remain independent of own properties of `globalThis`,
  and subsequent evaluations in that compartment MUST observe their committed bindings.
  Script instantiation, including detection of conflicting declarations and initialization state,
  MUST follow the supported ECMAScript script goal.
  Guest construction MUST require the approved `Compartment` constructor authority.
  An empty compartment MUST have only the approved initial globals.
  The holder of the compartment object MAY access its `globalThis` and exercise only the
  evaluation and other authorities explicitly granted by that object.

- **REALM-EVALUATE-1** — Ahead-of-time evaluation.
  The engine MUST execute only validated, admitted compiler artifacts.
  Host and guest evaluation MUST run code against the target compartment's globals and
  lexicals.
  Guest evaluation MUST NOT capture the caller's lexical environment or invoke a runtime
  parser or compiler.
  For each supported guest evaluation, the engine MUST resolve a submitted program through
  the target compartment's explicit admission authority.
  It MUST reject missing, invalid, and unauthorized programs before instantiating their
  declarations or running their instructions.
  The admission policy MUST distinguish source, compilation goal, and any compiler options
  that change execution semantics.
  The same admission policy MUST apply to any exposed mechanism that could turn guest strings
  into executable code.

- **REALM-CAPABILITY-1** — Endowments and cross-compartment references.
  Endowments convey only the values and capabilities explicitly designated by the creating
  authority.
  Creation MUST prepare the global bindings without implicitly calling getters, proxies, or host
  callbacks on an endowment bag.
  The approved argument and descriptor surfaces MUST define how ambiguous or unsupported
  inputs and collisions with protected globals fail.
  Realm isolation MUST follow references.
  A compartment MUST NOT read another compartment's globals, obtain its evaluator, or discover
  its private state unless an explicit reference grants that authority.
  Subject to the approved crossing policy, references crossing a compartment boundary MUST
  retain their identity and authority, including the home environment of callable values.
  Granting one method or object MUST NOT implicitly grant its originating compartment,
  evaluator, or any ambient host capability.

- **REALM-REENTRY-1** — Authority during calls.
  Calls across compartment boundaries MUST preserve the callee's lexical environment, the
  approved receiver behavior, and the delivery's execution context and fuel accounting.
  Authority MUST be derived from references accessible to executing code.
  A call MUST NOT supply the caller's private lexical environment or global object implicitly.
  Explicitly granted references, including the receiver and arguments, retain their authority.
  Engine-controlled callbacks and nested evaluations MUST obey the same boundary.
  Host-initiated reentry MUST use a defined scheduling boundary and MUST NOT expose an
  uncommitted delivery overlay to an independent host invocation.

- **REALM-HARDEN-1** — Object graph traversal.
  Native `harden(value)` MUST return the input value with its identity preserved.
  For objects, it MUST traverse the graph reachable through own string and symbol property
  descriptors and prototypes, including descriptor values and getter and setter functions.
  Traversing an accessor descriptor MUST NOT invoke the accessor.
  Cyclic graphs and repeated references MUST terminate with each object frozen according
  to its documented ordinary or exotic hardening policy.
  An implementation MUST traverse shallow-frozen objects unless it can certify their graph
  is already transitively immutable under this contract.
  Writes, deletions, additions, descriptor changes, and prototype changes MUST obey ECMAScript
  rules for frozen objects, including strict failure where required.
  Native harden rejects a Proxy or a view whose internal method cannot prevent extensions.
  Reject during graph validation without invoking traps or mutating the input graph.
  Exotic objects MUST follow the documented wrapper policy for their internal mutability.
  Successful hardening MUST NOT claim to freeze function closure state, private fields, or
  mutable internal slots merely because the containing object is frozen.
  For an admitted native Map, harden MUST freeze the wrapper, visit its own descriptors,
  and follow its prototype.
  The entry key and value references in the Map's native slots are outside that traversal.
  A holder of the Map still has entry mutation authority through its native methods.
  The [persistent map contract](persistent-map.md) governs the lifetime of those slots.
  For Arrays, visit present own property descriptors and preserve holes.
  Promise state and ArrayBuffer backing bytes are internal state beyond descriptor traversal.
  Hardening a view whose internal method allows it makes it nonextensible and freezes its ordinary own
  descriptors and prototype graph. Indexed elements retain standard behavior,
  including mutation through valid byte aliases.
  `Object.freeze` retains ECMAScript semantics and throws a catchable `TypeError` for nonempty
  views. A hardened nonempty view does not pass `Object.isFrozen`.
  Freezing an ArrayBuffer wrapper leaves existing aliases and their byte mutation authority intact.

- **REALM-DETERMINISM-1** — Sources and native jobs.
  The initial globals and their shared intrinsic graph MUST NOT expose ambient nondeterminism
  or authority.
  Any supported clocks, randomness, locale-sensitive operations, and externally completed jobs
  MUST use explicitly specified deterministic inputs or explicit host capabilities.
  Promise reaction, thenable and resume jobs MUST run in enqueue order across compartments
  in the isolate. A job starts after the executing JavaScript stack is empty.
  Preserve the enqueue-time active script association and run each job under the authority
  of its callable or saved continuation.
  A job return or throw completes that job according to ECMAScript.
  The VM continues draining runnable jobs through delivery quiescence under the turn contract.
  Guest code MUST NOT observe a snapshot or resume, including changes to runnable order,
  Promise settlement, lexical authority, or logical fuel.
  The profile MUST specify which deterministic native surfaces exist and how unavailable
  operations fail.
  Endowments used in persistent turns remain subject to the
  [turn effects contract](turn.md).

## Vectors

- **REALM-LOCKDOWN-1** — In the first evaluation, inspect and try to replace a method on a shared
  prototype in strict mode.
  The method is frozen and mutation throws.
  Repeat `lockdown()` and compare previously obtained method and prototype references with
  the current ones.
  All identities remain equal and `lockdown({})` throws `TypeError`.
  Inspect well-known and registered symbol identities across both compartments.
  Verify that the shared `Symbol` function is frozen, that `Symbol()` creates a fresh
  identity on each call, and that `new Symbol()` throws `TypeError`.
  Retain registered and fresh symbols, reopen, and compare them with `Symbol.for` and
  freshly created symbols of the same description. The registered symbol keeps its
  identity and the fresh identities remain distinct.
  Try to compile source via `eval`, the global `Function`, a function object's constructor,
  and the constructor obtained by walking to its prototype. Repeat the prototype checks
  on generator, async and async-generator functions.
  Every path fails without executing the source.
- **REALM-COMPARTMENT-1** — Create compartments A and B through the host.
  Commit a global property and a global lexical declaration in A.
  A later evaluation in A sees both by identifier, and the lexical does not become an own
  property of `globalThis`.
  B sees neither binding.
  Evaluating `this === globalThis;` returns `true` in each strict Script, including
  when A requests evaluation in B through B's authorized evaluator.
  A bare call of an ordinary strict function still receives `undefined`.
  A and B observe the same approved shared intrinsic identities, including
  `Compartment.prototype`, `Map`, and `Map.prototype`, and distinct identities for their
  `Compartment` constructor references.
  A conflicting redeclaration in A fails according to the supported script goal.
  Repeat isolation checks with a guest-created child and verify that it begins with
  an empty admission table.
- **REALM-EVALUATE-1** — In A, create a child with `new Compartment()`, keep its reference,
  and try `child.evaluate("globalThis.answer = 42;")`.
  The call throws `SyntaxError` and `child.globalThis` has no own `answer` property.
  Commit the child reference, then have the host explicitly admit and commit that exact script
  for the child.
  Reopen in a runtime-only process and evaluate it through the saved reference in a subsequent
  delivery.
  The child's global receives `answer` and A's does not.
  A source admitted for a different target or goal, or the same text with added whitespace,
  receives the same `SyntaxError` before updating bindings.
  Attempt to substitute altered bytes for a previously authorized artifact identity.
  Admission rejects the substitution.
  A detached evaluator and an argument with an observable string conversion each receive
  `TypeError` without running guest conversion or admitted code.
  Finally, explicitly endow the child with a reference to a different admitted compartment
  and exercise that granted authority without transmitting the child's own authority.
- **REALM-CAPABILITY-1** — Explicitly endow A and B with the same approved crossing object and
  check shared identity and the visibility of allowed mutations.
  Endow only A with a second value and verify B has no reference to it through its initial
  globals.
  Call `new Compartment({shared: shared})` and confirm `child.globalThis.shared` is the
  exact granted reference.
  Test an accessor bag with a counter, a symbol key, a bag with a custom prototype,
  a protected binding collision, and one excess argument.
  Each throws `TypeError` before creation or invoking the accessor.
- **REALM-REENTRY-1** — Pass a callable from A to B, invoke it from B, and have it invoke an
  explicitly passed callback in B.
  Each function sees its own home globals and closures.
  Both calls debit the initiating delivery's budget.
  Attempt an independent host entry while this delivery is active and verify that it cannot
  observe the pending changes.
- **REALM-HARDEN-1** — Harden an object with a self-edge and an aliased child.
  Verify the identity of the result and that every reachable object is frozen.
  Confirm a strict write fails.
  Separately harden `Object.freeze({child: {}})` and verify the formerly mutable child
  becomes frozen.
  Call a hardened function that updates a captured counter and verify the counter can still
  change.
  Use `Object.create` and `Object.defineProperty` to test a custom prototype, a child under
  `Symbol.toStringTag`, and getter and setter descriptors.
  Verify the prototype and symbol-keyed child are frozen, that prototype replacement fails,
  and that accessor functions are frozen without calling them.
  For a Map, insert a mutable object under a string key, attach a different ordinary object
  as an own property, and harden the Map.
  The Map wrapper and attached object are frozen, the entry object is still mutable,
  and native `set` and `delete` still update the entries.
  If an object is both an entry and reachable through an own descriptor, that ordinary path
  still freezes it.
  Harden a sparse Array and verify a hole remains absent and its own value objects freeze.
  Harden an ArrayBuffer and mutate its bytes through an existing Uint8Array view.
  The wrapper freezes and the view observes the byte write.
  Harden the view with an ordinary own property containing a mutable object.
  Its ordinary property and that object freeze, but writes to the view's indexed bytes still
  succeed and are visible to other views.
  `Object.isFrozen` is false for the nonempty view, and `Object.freeze` throws `TypeError`.
  An empty view hardens and passes `Object.isFrozen`.
  Hardening a view over a resizable ArrayBuffer throws `TypeError` and leaves its
  descriptors and extensibility unchanged.
  Harden a pending Promise, settle it using an existing resolver and verify its reactions run.
- **REALM-DETERMINISM-1** — With fixed initial state and inputs, run code in two isolates that
  queries every approved deterministic source.
  Compare values.
  Register reactions in multiple compartments and suspend an async function awaiting a
  pending Promise. Commit at quiescence, then resolve it with a thenable in a later delivery.
  Compare job order with and without reopen between deliveries and check that each callback
  and continuation uses its home compartment.
  Run with a source absent and verify that the same operation cannot fall back to ambient
  host time, randomness, locale, or job scheduling.
  Evaluate
  `try { new Map(1); } catch (e) { e.message === "" && e.stack === undefined && new TypeError("explicit").message === "explicit"; }`.
  Both isolates yield `true`, even if host-only diagnostics differ.

The [persistent Script compartment registry](../registries/script-compartments.md) specifies
operation ordering and integration vectors for checkpoint, async, and browser execution.
The [Native Errors registry](../registries/script-native-errors.md) specifies shared
error identities and their behavior across reopen in profile 26.

## Decisions

- [realm-capabilities](../decisions/realm-capabilities.md)

## Open questions

- Should a later profile support constructor or evaluation options, or allow explicit
  delegation or revocation of source admissions?
- Which exotic objects, proxies, and deterministic native sources should later tiers expose?

## Sources

- hardenedjs
- ecma262
- ecma262-realm
