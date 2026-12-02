---
id: derived-classes-test262
kind: registry
target: rust
depends: [derived-classes, script-derived-classes, script-derived-class-abi, test262, sqlite, base-classes-test262]
affects: [DERIVEDCLASS-QUAL-1, DERIVEDCLASS-NATIVE-1, DERIVEDCLASS-VERIFY-1, DERIVEDCLASS-RECOVER-1, TEST262-SELECT-1, TEST262-RUN-1, AOT-VERIFY-1, AOT-RESTART-1]
---

# Planned native qualification for public derived classes

## Pinned inventory

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus tree
SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The [development inventory](derived-classes-test262-cases.tsv) records 463 strict
IDs, of which 80 expect parse SyntaxError and 383 use ordinary evaluation.
The file's SHA-256 is
`07acc119194bc7e6776a131d85022f323e750390ba208112a2cc57e198e43002`.
The first column after the header, with a line feed after each case ID,
has SHA-256 `d0ab0560eee13403ea26ef8f4ec9ae59c82c8facfc12f8e36548dd137fb5ce30`.

Derive the 456 rows marked `class` from the `--deferred` output of the
[base class inventory generator](base-classes-test262-inventory.mjs), using the
pinned corpus and unchanged engine-free release inventory.
Require the exact deferred output digest recorded in the
[base class qualification registry](base-classes-test262.md).
Keep every row whose comma-delimited dependencies include the exact token
`derived`. Retain its original dependencies as inventory provenance.
Add the seven rows marked `companion` by exact ID.
Join against the selector inventory by path and variant, require selected
engine-free outcomes, copy negative phase and type and include order, then sort
by case ID. Use `evaluate` for ordinary execution and `-` for absent columns.
A previous dependency label, including `new-target`, records how a case was
classified during base class work. It does not decide profile 34 applicability.
The development inventory is a focused slice of the release inventory.

The syntactic inventory tool can identify candidates.
Only the PigIron strict Script parser can certify the phase and kind of a
negative result under its admission rules.
Where a case reaches supported heritage or constructor behavior alongside a
separate unsupported feature, record each independent disposition and add a
direct supported witness.
Examples include absent native families, private elements, fields, static
blocks, dynamic compilation, alternate-target public reflection and multi-Script
fixtures. Keep each inherited selector exclusion or review row in the full report.
An official case that attempts to override a protected intrinsic may fail before
its constructor behavior is reached.
In particular, preserve the official result for
`test/language/statements/class/subclass/default-constructor-spread-override.js#strict`
and use a separate dispatch witness with an actual argument list and a zero
iterator-work observation.

Run identical runner, corpus, harness and policy bytes against profiles 33 and 34.
Record native phase, error kind or observable result, and run the full strict
inventory comparison, including exact IDs for outcome and phase changes outside
the development shard.
Class and `super` dependencies can appear inside built-in fixtures or harnesses.
Account for each unexplained failure or selection delta before claiming native
qualification. This registry stages inventory only.

## Direct Script oracles

Use the strict Script execution entry point and compare exact Values or named
error kinds. Each row is a separate Script. Guest catches demonstrate exception
semantics and control flow; they do not certify engine failure handling.

| Witness | Observation |
| --- | --- |
| `class A {} class B extends A {} const b = new B; [Object.getPrototypeOf(B) === A, Object.getPrototypeOf(B.prototype) === A.prototype, b instanceof B, B.length];` | `[true, true, true, 0]` |
| `let s = ''; class A {} function h() { s += 'h'; return A; } class B extends h() { [(s += 'x')]() {} [(s += 'y')]() {} } s;` | `'hxy'` |
| `let s = 0; try { class C extends C { [(s = 1)]() {} } } catch (e) { s += e.name === 'ReferenceError' ? 2 : 4; } s;` | `2` |
| `class A {} class B extends A.bind(null) {}` | Runtime TypeError from missing bound superclass prototype |
| `function A() {} A.prototype = null; class B extends A {} [Object.getPrototypeOf(B) === A, Object.getPrototypeOf(B.prototype) === null];` | `[true, true]` |
| `class C extends null { constructor() { return {}; } } [Object.getPrototypeOf(C) === Function.prototype, Object.getPrototypeOf(C.prototype) === null, new C instanceof C];` | `[true, true, false]` |
| `class C extends null {} new C;` | Runtime TypeError |
| `class C extends null { constructor() {} } new C;` | Runtime ReferenceError |
| `class C extends null { constructor() { return null; } } new C;` | Runtime TypeError |
| `class A {} class B extends A { constructor(f = () => this) { let early; try { f(); } catch (e) { early = e.name; } const x = super(); x.v = [early, f() === x, new.target === B]; } } (new B).v;` | `['ReferenceError', true, true]` |
| `let f; class A {} class B extends A { constructor() { f = () => super(); return {}; } } const replacement = new B; const bound = f(); [replacement === bound, bound instanceof B];` | `[false, true]` |
| `let seen = 0; class A { constructor() { seen += 1; } } class B extends A { constructor() { super(); try { super(); } catch (e) { this.name = e.name; } } } const b = new B; [seen, b.name];` | `[2, 'ReferenceError']` |
| `let seen = 0; class A {} class B extends A { constructor() { super((seen += 1)); } } Object.setPrototypeOf(B, null); try { new B; } catch (e) { seen += e.name === 'TypeError' ? 2 : 4; } seen;` | `3` |
| `class A { constructor() { this.a = 1; } } class Z { constructor() { this.a = 2; } } class B extends A { constructor() { super(Object.setPrototypeOf(B, Z)); } } [(new B).a, (new B).a];` | `[1, 2]` |
| `let n = 0; class A {} class B extends A { constructor() { try { super[n++]; } catch (e) { super(); this.kind = e.name; } } } const b = new B; [n, b.kind];` | `[0, 'ReferenceError']` |
| `let n = 0; function A(x, y) { n = x * 10 + y; this.target = new.target; } const H = A.bind(null, 2); H.prototype = A.prototype; class B extends H {} const T = B.bind(null, 5); const b = new T; [n, b.target === B, b instanceof A, b instanceof B];` | `[25, true, true, true]` |
| `class A {} class B extends A { constructor() { try { return false; } finally { return super(); } } } new B instanceof B;` | `true` |
| `class A {} class B extends A { constructor() { function f() { super(); } } }` | Parse SyntaxError even if `f` is unreachable |
| `class A {} class B extends A { m() { super(); } }` | Parse SyntaxError |
| `class B { constructor() { super(); } }` | Parse SyntaxError |
| `const x = {}; class O extends Object {} const o = new O(x); [o === x, Object.getPrototypeOf(o) === O.prototype];` | `[false, true]` |
| `class A extends Array {} const a = new A(3); [Array.isArray(a), a.length, 0 in a, a instanceof A];` | `[true, 3, false, true]` |
| `class E extends TypeError {} const e = new E('x'); [e instanceof E, e instanceof TypeError, e.message];` | `[true, true, 'x']` |
| `class I extends Iterator { next() { return { done: true }; } } const i = new I; [i instanceof I, i[Symbol.iterator]() === i, i.next().done];` | `[true, true, true]` |
| `class S extends Symbol { constructor() { return {}; } } [Object.getPrototypeOf(S) === Symbol, new S instanceof S];` | `[true, false]` |
| `let s = ''; function A() {} const H = A.bind(null); Object.defineProperty(H, 'prototype', { get() { s += 'p'; return A.prototype; } }); class B extends H { [(s += 'k')]() {} } [s, Object.getPrototypeOf(B.prototype) === A.prototype];` | `['pk', true]` |
| `let n = 0; class A { constructor() { if (++n === 1) throw 17; } } class B extends A { constructor() { try { super(); } catch (e) { if (e !== 17) throw e; } super(); } } [(new B) instanceof B, n];` | `[true, 2]` |
| `class B extends Boolean {} class N extends Number {} class S extends String {} const b = new B(1), n = new N('12'), s = new S('xy'); [b instanceof B, b.valueOf(), n instanceof N, n.valueOf(), s instanceof S, s[1], s.valueOf()];` | `[true, true, true, 12, true, 'y', 'xy']` |
| `class E extends AggregateError {} const e = new E([8], 'x', { cause: 9 }); [e instanceof E, e instanceof AggregateError, e.message, e.errors[0], e.cause];` | `[true, true, 'x', 8, 9]` |
| `let seen; class M extends Map { set(k, v) { seen = Object.getPrototypeOf(this) === M.prototype; return super.set(k, v); } } const m = new M([[1, 2]]); [seen, m instanceof M, m.get(1), m.size];` | `[true, true, 2, 1]` |
| `let seen; class S extends Set { add(v) { seen = Object.getPrototypeOf(this) === S.prototype; return super.add(v); } } const s = new S([7]); [seen, s instanceof S, s.has(7), s.size];` | `[true, true, true, 1]` |
| `let resolve; class P extends Promise {} const p = new P(r => { resolve = r; }); resolve(3); [p instanceof P, p instanceof Promise, typeof resolve];` | `[true, true, 'function']` |
| `class B extends ArrayBuffer {} class U extends Uint8Array {} const b = new B(4), u = new U(b, 1, 2); u[1] = 9; [b instanceof B, b.byteLength, u instanceof U, u.buffer === b, u.byteOffset, u.length, new Uint8Array(b)[2]];` | `[true, 4, true, true, 1, 2, 9]` |

Two ordering vectors use pinned algorithm oracles.
The prototype mutation during SuperCall arguments uses the superclass captured
before the update for the first construction and the updated parent for the
second. The bound superclass prototype getter runs before the computed key.
These expected sequences come from the pinned SuperCall and class definition steps.

Use the PigIron-only Compartment witness
`class C extends Compartment {} const c = new C({ sample: 41 });`
and require `Object.getPrototypeOf(c) === C.prototype`,
`c.globalThis.sample === 41`, and `typeof sample === 'undefined'`.
The internal distinct-target vector records the target prototype getter
before the endowment validation failure and checks Object.prototype fallback
separately from the direct constructor's Compartment.prototype.

Extend the family vectors to every admitted native constructor identity.
Observe a real brand operation as well as the exact prototype wherever the
family provides one. In dispatch vectors with a distinct ordinary target,
set its allocatable prototype to null,
a primitive, or an object and check the family-specific fallback or exact
result. Confirm callback and error order with observable logs. Include Promise
executor failure and escaped settlement, a Compartment subtype with preserved
endowment isolation and profile-specific prototype selection, and adversarial
coercion and exception priority for array lengths and byte overloads.

## Recovery, refusal and predecessor controls

- Suspend in named heritage and a later computed method key in separate
  deliveries. Reopen natively and check exactly-once heritage and key evaluation,
  class TDZ, completed member identity and inheritance. Repeat with an abrupt
  resume and compare observable effects and lexical restoration.
- Commit two escaped arrows that share a still-uninitialized binding. Reopen and
  observe ReferenceError from the reader. Bind from the second arrow, reopen,
  and observe the identical branded receiver in both. Attempt duplicate bind
  after successful superclass work and check its ReferenceError and prior state.
  Repeat with nested arrows and a suspended async arrow.
- Reopen while a subclass Promise is pending. Settle once through the retained
  resolving pair and confirm the same Promise brand and prototype in subsequent
  reactions. Fault the commit of a bind or settlement and apply the exact-head
  recovery protocol before retrying.
- Corrupt each new wire or saved-state role in isolation. Require rejection for
  an unreachable unowned SuperCall, a forged synthetic body, a private builder
  value at a public edge, wrong-stage continuation, missing receiver state, stale
  constructor, wrong artifact or profile, and duplicate or extraneous ownership.
- Qualify exact and one-short fuel on formation, lexical capture, duplicate bind,
  guest throw and native allocation. Verify failed delivery rollback of receiver,
  jobs, frontier and output with an earlier quiescent delivery still staged.
- Run canonical profile 32 and 33 artifact and checkpoint controls under their
  exact tuples, including base construction, lexical new.target and native
  same-target construction. Reject crossed checkpoint, wire, manifest, schedule
  and grant combinations before decoding candidate state.
- After native Rust and SQLite acceptance, require the same semantic and
  exact-row transfer controls for the browser adapter before claiming parity.

## Native SQLite receiver and heritage measurements

The [cold-process fixture](../../tests/derived_classes_sqlite.rs) compares two stores
with 1 and 256 additional live derived activations. Each retains its own receiver
through a reachable arrow. A separate constructor returns an object before its
async arrow finishes a pending `super(await gate)`. The fixture changes the
constructor's parent while it is suspended. A generator is also parked inside
a second class's heritage expression.

| Fresh-process delivery | Guest credits | Successful reads of derived records | SQLite records read | SQLite bytes read |
| --- | ---: | ---: | ---: | ---: |
| Resume the saved superclass call and advance the generator to a computed key | 292 | 5 | 294 | 14,836 |
| Finish the class, construct it, and read both receivers | 440 | 6 | 370 | 17,296 |

Each column matched at both sizes. Both deliveries recorded zero SQLite
full-scan steps. A restart with 291 credits left the parked revision intact
and published no batch. A second process replayed with exactly 292 credits
and emitted the value from the original superclass. Injecting a failure on
the receiver-binding write left the same revision available for replay.
Removing the parked heritage's reverse owner caused the next cold delivery
to reject the checkpoint before publication.

Reproduce these measurements from the repository root.

```sh
cargo test --locked -p pigiron --features native-sqlite --test derived_classes_sqlite -- --nocapture
```
