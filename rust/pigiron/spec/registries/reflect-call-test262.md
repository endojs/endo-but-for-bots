---
id: reflect-call-test262
kind: registry
target: rust
depends: [reflect-call, script-reflect-call, intrinsic-manifest-v16, derived-classes-test262, test262, sqlite]
affects: [REFLECTCALL-QUAL-1, REFLECTCALL-APPLY-1, REFLECTCALL-CONSTRUCT-1, REFLECTCALL-LIST-1, REFLECTCALL-METER-1, REFLECTCALL-COMPAT-1, INTRINSIC-V16-SHAPE-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Native qualification for public Reflect call and construction

## Pinned inventory

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus
tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The [development inventory](reflect-call-test262-cases.tsv) has 20 strict IDs
and SHA-256 `591053a4439cf07c59f6a2967569c96ae67ee95133967321f4a8f5b771e9b9a5`.
Its first column after the header, each ID followed by a line feed, has SHA-256
`cfb583c58ebfec79a3889fc1365e40dac9b56f80d740604545c17abfaf374e56`.

From the engine-free selector inventory take every strict row under
`test/built-ins/Reflect/apply/` and `test/built-ins/Reflect/construct/`, including
the review row, and the exact companion
`test/language/statements/class/subclass/default-constructor-spread-override.js#strict`.
Keep selector outcome, reason, phase, error type and ordered includes.
Use `evaluate` for ordinary evaluation and `-` for an absent field.
Sort by case ID.
The 19 selected rows use ordinary evaluation. The one review row keeps its review status.
These inputs do not record results.

Qualify with the native adapter, unchanged official sources and harness, and identical
runner, corpus and policy bytes for v34 and v35. Preserve actual outcomes and distinguish
harness failures, admitted guest evaluation and unexecuted reviews.
Run an exact-ID baseline comparison outside the focused shard using the full inventory
and account for changes, including cases whose harness uses `isConstructor.js`.
Preserve the 134 other strict Reflect rows in the full report, including inherited
`Reflect.ownKeys` behavior. Broader Reflect methods, Proxy, Date, global Function and
runtime compilation retain their inherited dispositions.
Do not disable assertions, inject those capabilities, relabel results or modify broad
selection to manufacture a pass.

| Cases or circumstance | Independent disposition and qualification check |
| --- | --- |
| `apply/apply.js`, `apply/length.js`, `apply/name.js`, `construct/construct.js`, `construct/length.js`, `construct/name.js` | ES2025 tests configurable metadata or writable namespace edges. Preserve the actual official results and prove the locked tuple and exact values independently. |
| `apply/arguments-list-is-not-array-like-but-still-valid.js` | Runtime-compilation review includes `new Function()`. Keep the review and use an admitted ordinary function object as a direct array-like witness. |
| `construct/not-a-constructor.js` | The official test uses global Function as an argument to a rejected `new` expression. Argument resolution can fail before the construct role check. Check the same role with an admitted ordinary function argument independently. |
| `construct/newtarget-is-not-constructor-throws.js`, `construct/target-is-not-constructor-throws.js` | The official tests eventually evaluate absent `Date.now`. Use an admitted nonconstructible callable to prove the corresponding checks independently. |
| Default derived constructor companion | The test can fail when replacing the protected Array iterator. Preserve the official result and use an independent iterator-getter witness for list acquisition and default constructor forwarding. |
| A fixture or harness exits ahead of the claimed behavior | Record the actual phase, error kind and cause. Supply a separate direct Script witness for the behavior missing from that execution. |

## Direct native oracles

Run each line as separate strict Script. Compare exact Values, guest throw identity and
typed engine failures separately.

| Witness | Observation |
| --- | --- |
| `const a = {x: 7}; const f = function(v) { return [this === a, v]; }; const m = Reflect.apply; m(f, a, {0: 8, length: 1});` | `[true, 8]` |
| `let s = ''; const a = {get length() { s += 'l'; return {valueOf() { s += 'v'; return 2.9; }}; }, get 0() { s += '0'; this[1] = 9; return 8; }, get [Symbol.iterator]() { throw 1; }}; const r = Reflect.apply((a, b) => { s += 'c'; return a + b; }, null, a); [s, r];` | `['lv0c', 17]` |
| `const a = Object.create({get 0() {return this.x;}}); a.x = 9; a.length = 2; Reflect.apply((a, b) => [a, b], null, a);` | `[9, undefined]` |
| `let n = 0; const a = {get length() { n++; return 0; }}; try { Reflect.apply(42, null, a); } catch (e) {} try { Reflect.apply(class {}, null, a); } catch (e) {} n;` | `1` |
| `let n = 0; const a = {get length() { n++; return 0; }}; function T() {} try { Reflect.construct(T, a, undefined); } catch (e) {} try { Reflect.construct(() => {}, a); } catch (e) {} Reflect.construct(T, a); n;` | `1` |
| `const thrown = {}; let n = 0; const a = {length: 2, get 0() { throw thrown; }, get 1() { n++; }}; try { Reflect.apply(() => n++, null, a); } catch (e) { [e === thrown, n]; }` | `[true, 0]` |
| `function F(x, y) { this.v = [x, y, new.target]; } const B = F.bind(null, 2); function T() {} const proto = {}; const a = {length: 1, get 0() { T.prototype = proto; return 5; }}; const b = Reflect.construct(B, a, T); [b.v[0], b.v[1], b.v[2] === T, Object.getPrototypeOf(b) === proto, Reflect.construct(B, {length: 0}).v[2] === F];` | `[2, 5, true, true, true]` |
| `function F() { this.target = new.target; } function G() {} const B = G.bind(null); const b = Reflect.construct(F, [], B); [b.target === B, Object.getPrototypeOf(b) === Object.prototype];` | `[true, true]` |
| `class A { constructor(x) { this.x = x; this.t = new.target; } } class B extends A {} class C {} const b = Reflect.construct(B, {0: 5, length: 1, get [Symbol.iterator]() { throw 1; }}, C); [b.x, b.t === C, b instanceof C];` | `[5, true, true]` |
| `function T() {} const x = {}; const o = Reflect.construct(Object, [x], T); const a = Reflect.construct(Array, [3], T); [o === x, o instanceof T, Array.isArray(a), a.length, a instanceof T];` | `[false, true, true, 3, true]` |
| `const f = function(a) { return a; }; f[0] = 6; Reflect.apply(a => a, null, f);` | `6` |
| `const f = function() { return this; }; [Reflect.apply(f, null, []) === null, Reflect.apply(f, 3, []) === 3];` | `[true, true]` |

Also require the following paired and boundary controls.

- Probe primitive inputs, boxed strings, typed-array views, empty, missing, fractional,
  negative and Symbol lengths, a length getter mutating its own descriptor, a coercion
  callback throwing a sentinel, and a getter mutating a later inherited index.
  Run both methods and prove the target is called only after the final normal Get.
- Compare the native constructor families with their existing derived-class witnesses.
  Include distinct guest and native new targets, prototype getter failure and
  constructor-specific coercion ordering, object returns, brand-dependent operations,
  and fallback with a nonobject prototype. Repeat with a constructor from another
  compartment, including independently bound new targets and a body using its home global.
- In one isolate use distinct authorized compartments for the Reflect caller and
  strict target. Observe the callee's defining global and exact caller-supplied object
  receiver in the same call. Borrow a list getter defined in the target compartment
  and verify that it runs there with the original list object as its receiver.
- Verify both method roles and exact descriptors by direct Script and independent
  manifest inspection. Verify class constructors pass the callable precheck and later
  throw. Prove absent global Function and ordinary inert function behavior stay inherited.
- Verify exact count and byte caps, both neighboring values and the shared caps under
  reentry. Include reentry from a length getter, indexed getter and target call, and
  recursion through the Reflect identities. Distinguish length failure before any
  indexed Get from byte failure after the corresponding getter and before retention.
  Use one-below/exact fuel controls for observed checks, reads and retention.
- Compare data and accessor results containing the same 0-, 1-, 64- and 65-unit
  primitive strings, including a boxed String index, repeated references and a string
  receiver ignored by a bound target. Verify one-short and exact handoff budgets.
  An ordinary helper reached from an empty-list Reflect call must pay its normal
  argument cost when it receives a string created inside the target.
- Verify a failed delivery with staged effects rolls back and a retry starts with
  clear scratch counters. Exercise caught guest throws followed by a successful call.
  Save extracted and bound handles, then exercise reopen and transfer with native
  storage, including an ordinary async target retaining arguments across a yield.
  Require deterministic results and authenticated rolled-back or committed records.
- Produce and freeze v34 artifact and checkpoint bytes in an independent build
  containing only the qualified predecessor. Record the build revision, artifact
  and checkpoint digests, and the expected work and results for bare and retained
  consumer delivery. Reopen and replay those exact bytes through the new reader in
  their own tuples and compare values, names, work and records.
  Include a saved `Reflect.ownKeys` handle and verify that old Reflect omits both
  new keys. Do not regenerate artifacts or reseed the store before replay.
  Reject cross-tuple artifact, checkpoint, manifest and injected new native names.
  Check v35 bare and retained-consumer tuples exactly. The consumer invocation
  rules and codec are inherited.
