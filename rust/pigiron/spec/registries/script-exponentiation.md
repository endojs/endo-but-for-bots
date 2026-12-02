---
id: script-exponentiation
kind: registry
target: rust
depends: [script-coalescing, script-symbols, script-math, script-bindings-and-operators, script-object-methods, script-async, script-wire, script-instructions, intrinsic-manifest-v9, number-power, heap-point-records, checkpoint-store, turn, fuel, test262]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, LANG-COMPLETION-1, INTRINSIC-LIBRARY-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Deterministic Number exponentiation

Use the ES2025 [Exponentiation Operator][grammar], [Assignment Operators][assignment],
[GetValue][get-value], [numeric binary evaluation][binary], [Number::exponentiate][pow]
and [Math.pow][math-pow].

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Number Exponentiation (21) | 1 | 1 | 2097151 | 21 | `pigiron-script-work-21` | `locked-realm-bootstrap-v9` |

Require feature bits zero through twenty and exact version agreement for compilation,
artifact admission, grants, checkpoints and transfers.
Select on a fresh group at an administrative safe point.
Inherit profile 20 and its supported numeric domain. BigInt remains outside this slice.
The preceding [nullish coalescing profile](script-coalescing.md) inherits the
[Symbols profile](script-symbols.md).
The v9 manifest is a required successor to v8 for this combined profile and must be
reviewed with its own graph contract before activation. Do not enable profile 21 with a
missing or partially installed Math.pow descriptor.

## Strict grammar and evaluation

Recognize the existing longest-match tokens `**` and `**=`. Parse `**` above
multiplication, division and remainder, below UpdateExpression, and right-associatively.
An exponentiation with an operator has an UpdateExpression as its left operand and an
ExponentiationExpression as its right operand. Thus `2 ** 3 ** 2` is 512,
`2 * 3 ** 2` is 18, `(-2) ** 2` is 4, `2 ** -2` is 0.25, and valid
prefix and postfix update expressions may appear as bases.
Track the syntactic category through grouping, suffixes and prefix parsing, including
forms lowered to dedicated IR nodes. Reject `-2 ** 2`, `+x ** y`, `!x ** y`,
`~x ** y`, `typeof x ** y`, `void x ** y`, `delete o.x ** y` and
`await x ** y` in an async body as SyntaxError, before unsupported-feature reporting
for a recognized unary prefix. This does not enable general bitwise NOT.
Accept `(await x) ** y` and `x ** await y` in an async body.
An ungrouped unary expression encountered after `**` is valid by itself, but
`x ** -y ** z` is SyntaxError. Preserve existing source, expression depth and
stack limits for recursive right operands.

Parse `**=` with the same precedence and right association as other compound
assignments. Check the inherited strict simple-assignment-target rules, including
`eval`, `arguments`, call results and destructuring forms as invalid targets.
Support admitted identifier, ordinary dot/bracket and super dot/bracket references.
Ignore anonymous function name inference on this compound assignment.

For `left ** right` evaluate left and obtain its value, then evaluate right and
obtain its value. After both succeed, apply ToNumeric to the left and then the right.
In the admitted domain use the existing ToNumber path, with number-hint ToPrimitive,
ordered conversion callbacks and exact UTF-16 numeric string handling.
A Symbol primitive, including one returned from coercion, causes TypeError.
If a later profile adds BigInt, both ToNumeric calls and the numeric type check must
precede dispatch, including a mixed Number/BigInt TypeError.
Preserve the exact thrown value and skip all subsequent phases on abrupt completion.
Right association affects operator applications, while operand expressions still
evaluate in source order. In `a ** b ** c`, the inner application's conversions
and kernel run before the outer application's conversions.

For `target **= rhs`, form the reference once, GetValue once, and hold both
the same reference and the old value while evaluating and obtaining the RHS.
Apply the same conversion and kernel path as `**`. PutValue through the saved
reference with strict semantics. The expression yields the computed Number after
a successful write, regardless of a setter's return. An immutable binding or
nonwritable property is a write-phase failure; TDZ, an unresolved name, or a
throwing getter fails in the read phase. An admitted identifier keeps its selected
environment record and name, including across suspension. A reference to the
global environment selects its declarative or object component at each
GetBindingValue or [SetMutableBinding][global-set]. For example, a later global
lexical declaration can shadow a configurable global object property before the
write. Reusing the inherited Load and Store sequence is permitted when scope
layout and compartment semantics make it equivalent to keeping that reference.

For an ordinary bracket target, evaluate and obtain the receiver first, then evaluate
and obtain the key. At GetValue check the receiver for nullishness before key coercion.
Canonicalize the key to String or Symbol once, retain it, and perform the read with
the original receiver. The write uses that same receiver and canonical key against
the then-current property state. Never memoize the read's descriptor or getter as
the write destination. An object-valued key can return a different key on repeated
coercion, so duplicating the raw operands into inherited Get and Set is incorrect.
Dot access uses the IdentifierName string. Reuse the
[Super reference](script-object-methods.md#super-references) contract for super:
preserve the selected base, effective receiver and canonical key for the write.
A changed home prototype does not retarget an existing Super reference.

## Instructions, suspension and work

Use the existing Binary instruction with operand 15, `Binary::Exponentiate`.
Binary operand indices 0 through 14 remain unchanged.
Profile 20 ends at instruction tag `0x68`; the following tags extend the table in profile 21.

| Tag (hex) | Instruction | Immediate operands | Normal stack effect |
| --- | --- | --- | --- |
| `69` | `GetMemberReference` | None | Replace receiver and raw key with a protected receiver and canonical key pair followed by the fetched value. |
| `6a` | `SetMemberReference` | None | Consume the protected receiver and canonical key pair and the computed value above it, then push the same value. |

Gate the two instruction tags and Binary operand 15 in encoding and admission,
including in unreachable instructions.
Reject new encodings even if relabeled with predecessor headers.
Keep the existing two-input, one-output Binary stack effect and the inherited
lowerings for other operators.

Lower both ordinary dot and bracket targets with `GetMemberReference`, the RHS,
`Binary::Exponentiate`, and `SetMemberReference` after evaluating the receiver and key.
For a dot target use the IdentifierName string as the raw key, with the inherited
string-path debit during the read.
The saved receiver is the original evaluated non-nullish value, including an
admitted primitive.
Use it for both the read and the write, including as the receiver of an inherited
accessor call.
An absent or writable data property on a primitive follows the existing strict
member write rule and rejects.
Use ordinary property semantics at both phases, including a new lookup at the
write and the inherited integer-indexed behavior.
Validate the canonical write operand as a String or Symbol before property effects.

For a Super target reuse `SuperReference(0)`, `SuperGet(2)`, RHS evaluation,
`Binary::Exponentiate`, and `SuperFinish(0)`.
The existing protected pair holds the selected base and canonical key.
The frame's saved receiver supplies the same effective this at the read and write.
The inherited identifier `Load` and `Store` lowering preserves the selected
environment under the verified scope layout, with global component selection
performed in each phase.

Authenticate the ordinary protected pair by its `GetMemberReference` producer
site in the verified operand layout.
A normal read successor carries the new pair below the fetched value.
A throwing read consumes the two ordinary operands and produces no pair or value.
The write requires the matching kind of pair immediately below its ordinary
computed value, consumes both reference operands and the value on every edge,
and pushes the value only on success.
Ordinary instructions cannot consume, duplicate, or expose the pair.
Require matching producer-site and stack-position layouts at joins and enforce
inherited operand floors on protected control transfers.
Preserve the old value and reference components as existing serializable operands
and roots, with existing layout, quotas and tracing.
Validate the verifier-approved receiver and key positions in native resume and
checkpoint transfer.
The saved receiver must be non-nullish and the saved key a String or Symbol,
including an admitted dynamic Symbol.
Use existing value and reference validation in addition to these shape checks.
Do not serialize a host pointer, borrowed property handle, or numeric scratch state.
Resume restores exact operand order and Number bits.
A rejection of Await follows the inherited protected control flow and skips the
kernel and write.
A key that awaits suspends before canonicalization, and an RHS that awaits
suspends after the successful read.
The same rules apply when the RHS runs a nested compound assignment or the
expression is in try/catch/finally.

Charge the inherited one credit for every executed instruction and the existing
binding or property read, key coercion and strict write work at their original
phases.
For ordinary dot and bracket, debit one instruction each for
`GetMemberReference`, Binary, and `SetMemberReference`.
Charge ordinary member read and write work for the respective phases, including
their ordinary key inspection, lookup and callback costs.
Pay ToPropertyKey work once, during the read, under existing key coercion and
string charges.
Use the inherited string-path work for dot and bracket string operands.
The write uses the canonical key directly.
Use the existing prepared-Super debits on Super references.
Use the same instruction stream and debit sequence on supported storage adapters.

After obtaining both raw operand values, pay one credit immediately before each
attempted numeric conversion, left first. Add the normal conversion costs, including
one credit per started group of 64 UTF-16 code units for a String and ordinary
lookup and call work for Objects. Pay a single fixed
kernel credit after both successful Number conversions and before any classification
or arithmetic, also for NaN, zero and infinity. A numeric pair reaching Binary pays
four credits total for that instruction and its numeric work. The numeric work in a
native pow call similarly adds three credits to inherited call work. A first or
second conversion failure pays its attempted conversion and any work already done.
It pays no kernel or write debit. No kernel work pauses or schedules a job mid-call.
A resource stop rolls back the current delivery under the existing rule, including
its staged callback effects. Retry from the last committed frontier, which can be a
previously committed Await. Guest throws follow ordinary protected-region semantics.

## Shared frozen Math.pow

Install the canonical `Math.pow` node and its frozen Math descriptor from
the [v9 intrinsic manifest](../nodes/intrinsic-manifest-v9.md).
Match the existing profile 17 Math dispatch and profile-aware canonical-name handling.
There is no guest function or instance allocation for a call on two Numbers and no
heap point read by the numeric branch after dispatch.
A profile 20 image cannot decode the new intrinsic name.

The callee, receiver, and arguments still evaluate under ordinary call rules.
The native implementation ignores its receiver, converts only the first two
arguments, left to right via ToNumber, and uses undefined for each missing argument.
An extra argument expression still runs before the call. A normally converted NaN
cannot skip the second conversion. A conversion throw propagates unchanged.
Construction fails after normal argument evaluation without entering numeric
conversion. Borrowing, call, apply, bind, and spread use the same kernel and
coercion sequence. Persisted aliases and bound wrappers retain canonical identity
under the v9 graph.

## Closed units

The [Number power unit](../nodes/number-power.md) owns the bit-level contract,
finite reference and pinned vectors. Call it after both Number conversions.
Use the repository's review, red-first checks, selective lock and dependant
recheck workflow for the kernel and the separate
[v9 metadata unit](../nodes/intrinsic-manifest-v9.md). Admission depends on both
closed units. Assign the fixed credit after reviewing the published operation
and scratch-space bounds.

## Acceptance and conformance

- Verify the Test262 revision [380d42b73e4b386bdd4364655ca130b03c3ba735][test262]
  and the tree fingerprint in the runner profile
  (`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`). Run native strict variants in
  `test/language/expressions/exponentiation/` and `test/built-ins/Math/pow/`.
  The pinned inventory lists 44 and 28 strict cases respectively, with seven
  BigInt cases in the operator directory and seven unary-left parse negatives.
  Include `test/language/expressions/compound-assignment/left-hand-side-property-reference-topropertykey-once-exp.js`,
  the six direct or parenthesized `*-star-star-exponentiationexpression-*.js`
  assignment-target cases, and
  `test/language/expressions/object/cpn-obj-lit-computed-property-name-from-exponetiation-expression.js`.
  Keep independently unsupported and lockdown dispositions per case, including
  BigInt, private references, Reflect.construct in the constructor probe and
  descriptor assertions for pre-lockdown flags. Preserve parse-negative sources
  and require a parse-phase SyntaxError of the correct type.
- The existing [Test262 harness issue](../holes/test262-prototype-overrides.md)
  records the inherited frozen Object.prototype.toString failure from the
  unchanged `sta.js` assignment. Record the first observed failure on each
  case and preserve harness errors in the denominator. Parse negatives bypass
  the harness. Test direct guest fixtures for runtime coverage in the locked
  profile; report them separately from official variants.
- Trace operand evaluation and both conversions independently, including an
  inner application in a right-associated chain. Test Symbol TypeError, a
  throwing conversion getter or method, and a throwing or mutating RHS. For
  the member case trace receiver expression, key expression, key coercion,
  getter, RHS, left conversion, right conversion and setter in that order.
  Use a key whose second coercion would pick a different string, and a
  Symbol-returning key. Check nullish-base ordering and a setter observing its
  original receiver after the property or prototype has been changed in the RHS.
  Test a throwing setter, a failed write to a readonly target, and successful
  signed-zero storage and assignment results.
- Suspend with a still-pending Promise in `o[k] **= await p` and
  `super[k] **= await p`, cold reopen, then settle in a separate delivery.
  Retain the old fetched value and key even when the guest mutates the receiver,
  key object or home prototype before settlement. Also suspend `x **= await p` where the reference resolves
  to a configurable global object property, and introduce a shadowing global lexical
  binding in a separate delivery when admitted. Verify the global environment writes
  the new lexical binding using the originally fetched value. Include rejection, an Await in the key, a live left operand in `base ** await p`, and protected scopes.
  Compare fresh and cold runs in Memory and SQLite. Transfer and resume the same
  image in the browser. Reject malformed artifacts, bad resume shapes,
  unknown future native references and predecessors relabeled with the new
  operand. Preserve point-read budgets with a large unrelated heap.
- Measure exact work at each conversion and kernel boundary and the strict write
  boundary. Verify rollback of the failing delivery at one credit below the
  measured work, with exact retry and matching staged observations. Compare
  native and Wasm Number bits and fuel, including special cases, conversions,
  the recovered Await frontier and borrowed or bound Math.pow.
- Run a representative subset of the Number power unit's verified corpus through
  all three guest entry points and compare exact result bits on native and browser Wasm.

[grammar]: https://262.ecma-international.org/16.0/#sec-exp-operator
[assignment]: https://262.ecma-international.org/16.0/#sec-assignment-operators
[global-set]: https://262.ecma-international.org/16.0/#sec-global-environment-records-setmutablebinding-n-v-s
[get-value]: https://262.ecma-international.org/16.0/#sec-getvalue
[binary]: https://262.ecma-international.org/16.0/#sec-applystringornumericbinaryoperator
[pow]: https://262.ecma-international.org/16.0/#sec-numeric-types-number-exponentiate
[math-pow]: https://262.ecma-international.org/16.0/#sec-math.pow
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
