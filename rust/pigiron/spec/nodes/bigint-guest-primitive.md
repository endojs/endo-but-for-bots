---
id: bigint-guest-primitive
kind: behaviour
target: rust
world: open
prefix: BIGINT-GUEST
depends: [bigint-integration-roadmap, bigint-arithmetic, bigint-representation, string-slice-code-units]
upstream: [ecmascript:spec.html]
sources: [upstream:ecma262, upstream:ecma262-bigint-arithmetic]
---

# Native strict Script BigInt primitive

## Contract

This opt-in native development slice specifies the first guest admission under
the [BigInt integration roadmap](bigint-integration-roadmap.md).
The [development ABI](../registries/script-bigint-primitive.md) specifies tuple,
record framing, limits and charges.
The [Test262 registry](../registries/bigint-primitive-test262.md) pins inventory and witnesses.
Native qualification covers the compiler, independent Code admission, VM, MemoryStore and SQLite.
Apply the existing [Code](aot.md), [Heap](heap.md), [Map](persistent-map.md),
[metering](meter.md) and [delivery](turn.md) contracts.
The ECMAScript 2025 release target continues to require the complete roadmap
and the existing [strict conformance gates](test262.md#requirements).
Browser qualification requires separate evidence of parity and typed interchange under the same logical contract.

## Requirements

- **BIGINT-GUEST-LEX-1** Apply strict ECMAScript 2025 NumericLiteral grammar.
  Accept decimal zero and nonzero decimal digits, binary 0b/0B, octal 0o/0O,
  hexadecimal 0x/0X, and single separators between valid digits in each radix.
  The suffix is lowercase n. Reject adjacent, initial and terminal separators,
  decimal leading-zero forms, fractions, exponent forms, and the ECMAScript
  forbidden IdentifierStart and DecimalDigit follow set.
  Preserve proved NumericLiteral lexical errors through native conformance admission
  as parse SyntaxError before the harness. Preserve inherited predecessor outcomes
  and distinguish unsupported syntax and compiler admission bounds.
  The sign remains a separate unary operator.
  Where the inherited grammar admits LiteralPropertyName as NumericLiteral,
  accept a BigInt literal and use the exact decimal string of its NumericValue.
  This includes object, class and destructuring property names.
  Apply the ABI source-folding budget and emit the ordinary String name operand.
  Computed names retain runtime expression evaluation and ToPropertyKey.
- **BIGINT-GUEST-CODE-1** Independently verify canonical Code framing, nonnegative
  literal payloads, typed constant uses, canonical reconstruction and decoded
  expansion bounds. Apply existing source binding, digest and compartment grants.
  Execute already-admitted verified Code after process restart.
- **BIGINT-GUEST-PRIMITIVE-1** Evaluate literals to immutable mathematical integers.
  Unary minus flips sign and preserves canonical zero. Apply true BigInt typeof,
  ToBoolean and nullish classification. Strict equality compares exact same-type
  integers and gives false against other types without coercion. Apply the same
  mathematical equality in SameValue and SameValueZero for BigInt, including
  descriptors and collections. Treat BigInt as primitive for object-only checks.
- **BIGINT-GUEST-COERCION-1** Abstract ToNumber on BigInt throws TypeError,
  including after an object's ordinary primitive conversion. Unary plus uses
  ToNumber. Abstract ToString produces exact base-ten digits with a minus for
  negative values. Inherited String slice, property-key and template consumers
  use this operation where their algorithms require it. RegExp flags and
  unicodeSets getters retain their object-only TypeError. No new intrinsic
  identity is required.
- **BIGINT-GUEST-BOUNDARY-1** For admitted syntax, return an uncatchable native
  development unsupported outcome at the first reached unimplemented BigInt
  semantic branch. Preserve earlier operand evaluation, GetValue and coercion
  order, including exact earlier abrupt completions. This applies to remaining
  arithmetic, updates, ordering and loose equality requiring BigInt
  conversion or comparison, boxing and prototype-dependent operations, and
  existing built-ins with unfinished BigInt branches. Apply existing outcomes
  whenever the branch needs only admitted operations. Examples include
  same-type loose equality, String concatenation after both ToPrimitive calls,
  and ordinary TypeError on mixed numeric types after both ToNumeric calls
  in admitted binary arithmetic. Unsigned right shift with two BigInts also
  throws the ordinary TypeError after both ToNumeric calls. TypeError retains
  ordinary guest handling.
  Unsupported bypasses catch and finally and discards this delivery's staged
  writes, jobs and outputs. Earlier quiescent deliveries remain staged and the
  consumer retains sole control over checkpoint publication.
  It is distinguishable from fuel, quota, guest throws and corrupt checkpoint state.
  Inherit existing syntax gates.
- **BIGINT-GUEST-STATE-1** Admit the distinct Value tag in each existing general
  Value slot, including roots, bindings, properties, closure state, keys,
  results, Promise records and continuation operands. Preserve each
  constrained slot's narrower domain. Map operations and inherited Set key
  semantics use the full typed canonical Value bytes and retain their point
  layouts. Validate and round-trip exact-tuple native typed interchange.
- **BIGINT-GUEST-BOUNDS-1** Apply the ABI work and resource gates across source
  admission, Code verification, runtime execution and transfer validation.
  Prepay width-sensitive work before execution and copying. Use same-view
  metadata for selected point reads. Cold point hits and misses must return
  and decode zero unrelated key or value body bytes. Fuel and runtime quota
  failure abort the delivery without published writes or effects. Malformed
  persisted state uses the corruption boundary.
- **BIGINT-GUEST-QUAL-1** Qualify exact tuple isolation, cold replay, resource
  and fuel boundaries, canonical decode failures, rollback and unchanged
  predecessor applicability. Report official originals separately from locked
  directed checks.

## Vectors

Use the public admission, Script and store entry points. Run both native
backends and restart a separate SQLite process for cold witnesses.

| Area | Input | Required observation |
| --- | --- | --- |
| Radix and exactness | 0b1_001n === 0O1_1n && 0X0_9n === 9n && 9_007_199_254_740_993n === 0x20_0000_0000_0001n && 9007199254740993n !== 9007199254740992n; | true |
| Type, truth and sign | typeof -4n === "bigint" && !-0n && !!-4n && (0n ?? 1) === 0n && -0n === 0x0n && -(-4n) === 4n; | true |
| Distinct type | 4n !== 4 && 0n !== false && 0n !== null && 4n !== "4" && 4n !== {}; | true |
| Malformed tokens | Separate Scripts with 00n, 0_0n, 0b_1n, 0b2n, 0o8n, 0xGn, 1__2n, 1_n, 1.0n, 1e0n, 1N, 1nx, 1n2, and 1n\u0061 | Parse SyntaxError in each |
| Literal property names | let { 0x20_0000_0000_0001n: x } = { 9007199254740993n: 4 }; class C { 0b100n() { return x; } } new C()["4"]() === 4; | true |
| Coercion | String.prototype.slice.call(-9007199254740993n, 0, 5) === "-9007"; | true |
| Existing TypeError | Separate Scripts with +4n; String.fromCharCode({ valueOf() { return 4n; } }); 4n + 1; and 4n >>> 1n; | Catchable TypeError in each |
| Getter TypeError | For each key "flags" and "unicodeSets", call Object.getOwnPropertyDescriptor(RegExp.prototype, key).get.call(4n). | Catchable TypeError in each |
| Abrupt order | 4n + { [Symbol.toPrimitive]() { throw 7; } }; | Throws the exact Number 7 |
| Unsupported | With a durable Map m, run try { m.set(4n, 5); 4n + 1n; } catch (e) { m.set(4n, 6); } finally { m.set(4n, 7); } | Unsupported. Neither handler runs. Reopening shows the former Map, jobs and effects. |
| Durable identity | Commit let m = new Map(); m.set(9n, 0x20_0000_0000_0001n); m.set(9, "number"); m.set(0b1001n, -4n); let saved = m.get(9n); let read = () => saved; | After restart m.size === 2 && m.get(0o11n) === -4n && m.get(9) === "number" && read() === -4n && !m.has(10n). Iteration returns 9n then 9. Deleting and reinserting 0x9n appends it after 9. |
| Continuation and transfer | Suspend an activation evaluating -0x80000001n === await input. Export and import the typed native checkpoint, reopen, and resolve input to -0x80000001n through another admitted Script. | The suspended operand and selected records round-trip byte-for-byte. Result is true and fuel on resumed delivery agrees with the original checkpoint. |
| Bounded cold lookups | Compare selected short hits and misses with zero and 4,096 unrelated keys with 4,097-byte tagged Values. Test a selected key and value at the maximum width independently. | Identical charges for identical selected work. Zero unrelated record bodies returned. Replay at each calibrated debit boundary, including exactly enough fuel and one short, and verify rollback. |

For retry, read a wide BigInt from the same durable point repeatedly without
retaining the results. Choose a count whose scheduled byte debits exceed
8,388,608 while fitting the inherited structural limits.
Run against the same committed checkpoint with one credit short of the
successful schedule and then with sufficient fuel.
Require rollback on the short run and normal completion on retry.
For the predecessor-only control, run an admitted profile 45 workload under
both profiles with the same inherited fuel and profile-specific envelopes.
Require the same completion, inherited charge and logical state.

Separate native compiler receipts, verifier mutation evidence, canonical record and
effect digests, and replay trace totals from official Test262 totals.

## Decisions

The [development decision](../decisions/bigint-guest-primitive-development.md) applies to all eight requirements.
The [integration boundary](../decisions/bigint-integration-boundary.md) applies.
The development ABI supplies the candidate jointly versioned envelope and schedule.

## Open questions

Qualification must determine whether each inherited live-state and staging
capacity covers its new BigInt-bearing locations.
Release selection and subsequent native and portable milestones remain
subject to the integration roadmap.
