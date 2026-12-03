---
id: bigint-guest-arithmetic
kind: behaviour
target: rust
world: open
prefix: BIGINT-OPS
depends: [bigint-guest-primitive, bigint-arithmetic, bigint-representation]
upstream: [ecmascript:spec.html]
sources: [upstream:ecma262-bigint-arithmetic, upstream:ecma262-numeric-operator-coercion, upstream:ecma262-numeric-operator-references, upstream:ecma262-numeric-global-binding, upstream:ecma262-numeric-operator-updates, upstream:ecma262-numeric-operator-unary-and-binary, upstream:ecma262-numeric-operator-dispatch]
---

# Native guest BigInt arithmetic

## Contract

Profile 47 admits exact BigInt unary negation, binary `+`, `-`, `*`, `/`, `%`,
their five compound assignments and prefix and postfix `++` and `--`.
Unary plus retains its ToNumber behavior.
Use predecessor syntax, literal and Value admission, Number and String operator
semantics, and the catchable exception and [delivery trap boundaries](turn.md).
Use the Reference contract below for the admitted compound assignments and updates.
This is an open-world native integration node.
The Script, Value and embedding interfaces are inherited.
The [native ABI](../registries/script-bigint-arithmetic.md) specifies the tuple,
Rust leaf binding and exact adapter charges.

The following Rust type describes the mapping at the post-coercion boundary.
It adds no public Rust API or wire discriminant.

```rust
enum BigIntOperator {
    Negate,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Increment,
    Decrement,
}
```

A request receives already-coerced canonical BigInts, one for negate and updates,
and two for binary execution.
A successful request produces one canonical BigInt.
A zero divisor produces the realm's catchable RangeError after the leaf dispatch debit.
The adapter's resource outcomes terminate the delivery independently of guest exception handling.

## Requirements

- **BIGINT-OPS-UNARY-1** Evaluate the operand and get its value once.
  Unary plus calls ToNumber and gives TypeError if its primitive input is BigInt.
  Unary minus calls ToNumeric and selects the inherited Number negation or exact
  BigInt negation.
  Preserve ordinary primitive conversion side effects and throws.
- **BIGINT-OPS-BINARY-1** Evaluate and get the left operand, then evaluate and get
  the right operand, and then coerce.
  For addition call ToPrimitive with the default hint on each value, left first.
  If either primitive is a String, call ToString on the left then the right and
  concatenate under the inherited String contract.
  Otherwise call ToNumeric on those primitive results, left first.
  For subtraction, multiplication, division and remainder call ToNumeric on
  the original values, left first.
  ToNumeric converts an object with number hint, returns a BigInt primitive as
  is, and applies ToNumber to other primitives.
  Check numeric types after both conversions, throwing TypeError for disagreement.
  Propagate any prior abrupt completion and skip later phases.
  Two Numbers retain inherited dispatch and billing.
  The predecessor's TypeError for two BigInts on unsigned right shift
  and its unsupported outcomes for other deferred BigInt branches still apply.
- **BIGINT-OPS-EXACT-1** Dispatch two BigInts to the exact leaf, selecting signed
  canonical addition, subtraction, multiplication, truncated quotient or remainder
  as appropriate.
  Division truncates toward zero.
  Remainder has the dividend's sign when nonzero.
  Canonical zero has no negative sign.
  For either divisor operation with a zero divisor, throw RangeError at the
  specified dispatch phase, independent of operand width, after both conversions.
- **BIGINT-OPS-REFERENCE-1** For compound assignment resolve the applicable
  inherited strict reference once, including its target and receiver.
  GetValue precedes RHS evaluation and GetValue.
  Reuse that reference with its already-converted property key through both
  operations, including RHS and coercion reentrancy.
  Apply the binary rules and then perform one PutValue followed by the
  result, stopping on any abrupt completion.
  For an update resolve and read the same way, apply ToNumeric once, and
  add or subtract one in that numeric type.
  PutValue succeeds before returning the new numeric value for prefix or
  the old converted numeric value for postfix.
  The write obeys the inherited receiver, brand, and strict write
  rules, including for accessors, immutable cells and read-only references.
  A Global Environment Record delegates to its current declarative or object
  record without resolving the lexical chain again.
  This applies wherever the predecessor admits the form, including its
  public, private and super reference forms.
  Apply the reference rules before numeric classification, including Number or
  String outcomes at the same compound assignment sites.
  When RHS evaluation suspends, preserve the selected reference in the inherited
  continuation schema and verify its liveness and shape at resume.
  Protected completions discard references left live by an abrupt completion.
- **BIGINT-OPS-WORK-1** Run the adapter only after coercion and same-type
  dispatch, or after a unary/update operand classifies as BigInt.
  Apply the fixed leaf dispatch first, semantic zero-divisor check second,
  workspace limit third, leaf bulk debit fourth, import debit fifth, and
  canonical output limit and result debit after the paid computation.
  Arithmetic errors preserve preceding guest effects under normal completion
  handling.
  A resource or host failure discards the active delivery's staged records,
  jobs and outbound effects and executes no catch or finally for the trap.
  Skip assignment or update writes on an arithmetic failure.
- **BIGINT-OPS-RESTART-1** Use the profile's exact tuple for Code, authenticated
  closure/grant resolution, consumer invocation, SQLite cold reopen and native transfer.
  Admit results in every inherited general Value slot, preserve canonical bytes
  and distinguish BigInt from Number keys.
  Replay the same digest and starting state with equal results, ordered logical
  debits and effects irrespective of cache state or supported native store.
  Retain profile 46's unsupported boundary and fuel for the preceding tuple.
  Reject cross-tuple relabelling or loading before guest use or publication.
- **BIGINT-OPS-QUAL-1** Qualify the locked arithmetic boundary, the guest operators
  and the retained profiles independently.
  Use the [pinned Test262 inventory](../registries/bigint-arithmetic-test262.md)
  and preserve official source, harness, variant, exclusions and diagnostics.
  Keep focused guest witnesses and resource/restart tests separate from original
  harness outcomes.

## Vectors

Expressions and fragments use strict Script. Error outcomes are catchable unless
specified as traps. Each fuel count is an adapter-only debit unless stated otherwise.

| Requirement | Input | Observation |
| --- | --- | --- |
| BIGINT-OPS-UNARY-1 | `[-0n, -9007199254740993n]` and separately `+{ valueOf() { return 4n; } }` | `[0n, -9007199254740993n]` with canonical zero; TypeError |
| BIGINT-OPS-BINARY-1 | `let t = ''; const o = { [Symbol.toPrimitive](h) { t += h; return 3n; } }; const r = o + (t += 'R'); [t, r]` | `['Rdefault', '3R']` |
| BIGINT-OPS-BINARY-1 | `let t = ''; const a = { get x() { t += 'L'; return { valueOf() { t += 'a'; return 1n; } }; } }; const b = { get x() { t += 'R'; return { valueOf() { t += 'b'; throw 7; } }; } }; try { a.x / b.x; } catch (e) { t += e; } t` | `'LRab7'`, no arithmetic dispatch |
| BIGINT-OPS-BINARY-1 | `let t = ''; try { ({ valueOf() { t += 'L'; return 2n; } }) / ({ valueOf() { t += 'R'; return 0; } }); } catch (e) { t += e.name; } t` | `'LRTypeError'`, no arithmetic dispatch |
| BIGINT-OPS-EXACT-1 | `[0xffffffffn + 1n, 0x100000000n - 1n, 0x100000001n * 0x100000001n]` | `[0x100000000n, 0xffffffffn, 0x10000000200000001n]` |
| BIGINT-OPS-EXACT-1 | `[7n / -3n, -7n / 3n, -7n % 3n, 7n % -3n, -1n / 2n]` | `[-2n, -2n, -1n, 1n, 0n]` |
| BIGINT-OPS-EXACT-1 | `0n / 0n` and `5n % 0n` | Catchable RangeError, one adapter credit each; zero adapter credits available gives a fuel trap instead |
| BIGINT-OPS-REFERENCE-1 | `let t = ''; const k = { toString() { t += 'k'; return 'x'; } }; let a = { get x() { t += 'g'; return { valueOf() { t += 'c'; return 4n; } }; }, set x(v) { t += v; } }; let r = a[k] *= (t += 'r', 3n); [t, r]` | `['kgrc12', 12n]`; one key conversion, getter and setter |
| BIGINT-OPS-REFERENCE-1 | `let x = { valueOf() { return 4n; } }; const a = x++; const b = --x; [a, b, x]` | `[4n, 4n, 4n]` |
| BIGINT-OPS-REFERENCE-1 | `let x = 5n; try { x /= 0n; } catch (e) { x -= 2n; } x` | `3n`; no write from the divide |
| BIGINT-OPS-REFERENCE-1 | `class C { #x = 5n; f() { return [this.#x--, this.#x += 8n, this.#x]; } } new C().f()` | `[5n, 12n, 12n]` |
| BIGINT-OPS-REFERENCE-1 | `class A { get x() { return this.v; } set x(v) { this.v = v; } } class B extends A { f() { this.v = 3n; let a = super.x++; let b = super.x *= 2n; return [a, b, this.v]; } } new B().f()` | `[3n, 8n, 8n]`, with the original super receiver |
| BIGINT-OPS-REFERENCE-1 | `const x = 0n; ++x` | Catchable TypeError at PutValue after the exact arithmetic phase |
| BIGINT-OPS-WORK-1 | `7n + 1n` with 20 and 19 credits left at the adapter boundary | 20 succeeds; 19 traps at result debit with 17 consumed |
| BIGINT-OPS-RESTART-1 | Increment a durable binding holding `0xffffffffn`, store the result in a Map as a key with value `3n`, commit and reopen cold; query with `0x100000000n` and with Number `4294967296` | Exact key Value bytes survive; the BigInt finds `3n` and the Number misses |
| BIGINT-OPS-QUAL-1 | Run original `test/language/expressions/division/bigint-arithmetic.js#strict` and a separate directed `-7n / 3n` under 47 | Record the actual original outcome and diagnostic; directed result `-2n` |

## Decisions

[Native development boundary](../decisions/bigint-guest-arithmetic-development.md)
assigns the opt-in tuple and resource policy for BIGINT-OPS-EXACT-1,
BIGINT-OPS-WORK-1, BIGINT-OPS-RESTART-1 and BIGINT-OPS-QUAL-1.

## Open questions

Native implementation and qualification of the assigned tuple are pending.
The [integration roadmap](bigint-integration-roadmap.md) retains exponentiation,
signed shifts, bitwise operations, relational ordering and unfinished equality,
intrinsics, wrappers, JSON, binary views, and browser and release qualification.
