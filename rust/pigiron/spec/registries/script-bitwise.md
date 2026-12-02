---
id: script-bitwise
kind: registry
target: rust
depends: [script-exponentiation, script-coalescing, script-math, script-bindings-and-operators, script-object-methods, script-async, script-wire, script-instructions, checkpoint-store, turn, fuel, test262]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, LANG-COMPLETION-1, AOT-LOWERING-1, AOT-EXECUTION-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-LINK-1, AOT-RESTART-1, HEAP-EXECUTION-1, TURN-REPLAY-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Number bitwise operators

Extend the [Number Exponentiation profile](script-exponentiation.md) with the
ES2025 [unary], [shift], [binary bitwise] and [compound assignment] operators
over its admitted Number domain. BigInt remains a release target outside this
increment.

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Number Bitwise (22) | 1 | 1 | 4194303 | 22 | `pigiron-script-work-22` | `locked-realm-bootstrap-v9` |

Require exactly feature bits zero through twenty-one. In the existing 56-byte
header, offset 10 carries profile bytes `16 00` and offset 16 carries feature
bytes `ff ff 3f 00`, in hexadecimal. Require exact tuple agreement in source
admission, compilation, artifacts, grants, checkpoint open and logical transfer.
Select the profile on a fresh group at an administrative safe point. Preserve
earlier profiles' syntax, lowering, wire bytes, metering and replay. Inherit v9
without graph changes and preserve the inherited Value and operand role encodings.

## Strict Script grammar

Recognize the longest-match punctuators `~`, `&`, `|`, `^`, `<<`, `>>`, `>>>`,
`&=`, `|=`, `^=`, `<<=`, `>>=` and `>>>=`. Preserve recognition of the inherited
relational and logical operators and the separate disposition of logical assignment.
Parse `~` as UnaryExpression with a UnaryExpression operand. The inherited
exponentiation restriction rejects `~x ** y` and `x ** ~y ** z` as parse-phase
SyntaxErrors and accepts `(~x) ** y` and `x ** ~y`.

The binary levels, from tighter to looser, are additive, shifts, relational,
equality, `&`, `^`, `|`, logical AND and logical OR. Each new binary level is
left-associative. The right operand of `??` begins at the bitwise OR level.
Allow mixtures of bitwise operators with `??`, preserving the inherited restriction
on mixing unparenthesized `??` with `&&` or `||`. Preserve the inherited handling
of the grammar parameter for `in` at the relational level and within grouping.
Keep existing expression depth and source limits.

Parse the six compound forms at the inherited assignment level, right-associatively.
Require a strict simple assignment target with any permitted grouping. Reject
`eval`, `arguments`, call results, optional chains, operator results and
destructuring targets as parse-phase SyntaxErrors. Admitted targets are
identifiers and ordinary or Super members, both named and computed. Compound
forms have no anonymous function name inference.
An optional chain that constitutes the assignment target is invalid.
In `(o?.x).y &= 1` the outer member is a valid target and the nested optional chain
retains its independent feature disposition.
Report a recognized invalid target as a parse-phase SyntaxError, including an ordinary
assignment or update applied directly to a grouped bitwise result.
An independently unsupported subexpression alone proves no early error.

## Evaluation and Number results

For `~x`, evaluate and GetValue of `x`, then apply ToNumeric. For a binary operator,
evaluate and GetValue of the left operand, then evaluate and GetValue of the right
operand, then apply ToNumeric to the left value, followed by ToNumeric to the
right value. Use the existing ToNumber path for the admitted domain, including
number-hint ToPrimitive, ordered callbacks and exact UTF-16 string conversion.
A Symbol from the operand or its coercion throws TypeError. Preserve throws
unchanged and skip all later phases on abrupt completion. Both binary
conversions run after both operand reads, even when one value is already NaN.

On the resulting binary64 Number, [ToUint32] maps NaN, either infinity and both
zero signs to zero. Otherwise truncate toward zero and reduce the resulting
integer modulo 2^32 into the interval [0, 2^32 − 1]. [ToInt32] interprets those
same bits as two's complement, subtracting 2^32 when the unsigned result is at
least 2^31. This is defined on the exact input Number, including finite inputs
beyond the safe integer range. Reuse the binary64 low-bit conversion underlying
`Math.imul` and `Math.clz32`. The conversion of the already obtained Number to
a word has no guest callbacks. No separate generated numeric unit is required.

| Operators | Words and operation | Number result |
| --- | --- | --- |
| `~` | Complement the operand's ToInt32 word. | Signed 32-bit integer. |
| `&`, `^`, `\|` | Combine the ToInt32 words bit by bit. | Signed 32-bit integer. |
| `<<` | Shift the left ToInt32 word left by the low five bits of right ToUint32, discarding overflow. | Signed 32-bit integer. |
| `>>` | Shift the left ToInt32 word right by the same count, extending its sign. | Signed 32-bit integer. |
| `>>>` | Shift the left ToUint32 word right by the same count, filling with zero. | Unsigned 32-bit integer. |

Every result is exactly representable as a Number. A zero result is +0.

For `target op= rhs`, form and read the reference once, evaluate and GetValue
of the RHS, apply the corresponding binary operation to the retained old value
and RHS value, then PutValue through the retained reference. A successful
assignment yields the computed Number. Reuse the strict read/write semantics
of [compound exponentiation](script-exponentiation.md#strict-grammar-and-evaluation),
including phase-specific throws and global environment component selection.
For ordinary computed members, check the base for nullishness after evaluating
the raw key and before canonicalizing it. Canonicalize once, during GetValue,
as in [update expressions](script-bindings-and-operators.md#update-expressions).
Use the original receiver and the retained canonical key for a fresh lookup at
write time. Super also retains the selected base across the RHS. Preserve the
effective receiver, even when the home prototype changes.

## Instructions, persistence and work

Extend the operand tables of the existing Unary and Binary instructions.
Retain their tags and stack effects.

| Instruction | Operand index (decimal) | Operator |
| --- | --- | --- |
| Unary | 5 | `~` |
| Binary | 16 | `&` |
| Binary | 17 | `\|` |
| Binary | 18 | `^` |
| Binary | 19 | `<<` |
| Binary | 20 | `>>` |
| Binary | 21 | `>>>` |

Gate these indices in encoding and admission, including unreachable instructions.
Earlier profiles reject artifacts containing new indices with predecessor headers.
The highest instruction tag remains `0x6a`.

Lower compound forms with the matching Binary operand in the inherited
exponentiation sequences. For identifiers use the verified Load and Store
sequence. For ordinary members use `GetMemberReference` before the RHS and
`SetMemberReference` after Binary. For Super use `SuperReference(0)` followed
by `SuperGet(2)`, then the RHS, Binary, and `SuperFinish(0)`. Inherit producer
site, matching layout, stack floors and shape checks for protected reference
operands, including checkpoint restore and transfer. An Await in an ordinary
computed key suspends before key canonicalization. An Await in a compound RHS
suspends after the read, preserving the old value and any protected pair below
it. Rejection skips the numeric operation and write. No numeric scratch state
is live across instructions. Preserve protected-region unwinding, tracing
and quotas, including nested assignments.

Charge one inherited instruction credit, one credit immediately before each
attempted guest numeric conversion, all inherited conversion work, and one
fixed kernel credit before word conversion or arithmetic, including inputs
that map to zero. A successful operator on Number operands costs three
credits for Unary and four for Binary, excluding operand evaluation and
reference work. Include the inherited conversion costs for Strings and
Objects. If either conversion throws, debit only through the attempted
conversion and skip the kernel and write. Apply the profile 21 prepared
reference work at the read and write phases, charging key coercion once.
The kernel uses bounded scalar work without heap access, scheduling or
allocation. A resource stop rolls back the current delivery and staged
effects. Retry from the last committed frontier, including an earlier Await.

## Acceptance and conformance

- Verify the [pinned Test262 tree] and fingerprint from the runner profile.
  Inventory the strict Script variants in `test/language/expressions/` for
  `bitwise-not`, `bitwise-and`, `bitwise-or`, `bitwise-xor`, `left-shift`,
  `right-shift`, and `unsigned-right-shift`. The seven directories contain
  233 files, six of which declare `noStrict`. Include the six operator
  families in `compound-assignment/`: legacy `S11.13.2_*` cases, strict
  `11.13.2-*-s.js` cases, strict target errors, whitespace cases, and
  `left-hand-side-property-reference-topropertykey-once-*.js` for
  `bitand`, `bitor`, `bitxor`, `lshift`, `srshift` and `rshift`.
  Include generated direct and parenthesized cases in `assignmenttargettype/`
  for the seven operator productions and computed-name cases for `|=`,
  including the object literal and the separately gated class expression and declaration forms.
  Include the twelve bitwise cases in the `compound-assignment-operator-calls-putvalue-lref--v`
  series (unsuffixed, 1 through 3, and 14 through 21) in the disposition check.
  All twelve are marked `noStrict` at this revision and retain their sloppy exclusions.
  Run the native release candidate with explicit `--script-profile 22` and the named
  `bitwise-development` shard, then run the full selected inventory with the same binary.
  Preserve the runner's strict directive wrapper and unchanged official harness.
  Re-evaluate the three `coalesce/chainable-with-bitwise-*.js` cases. Discover
  legacy and generated cases by path and production as well as feature metadata.
  Use the native strict selector without rewriting sources. Preserve independent
  BigInt, private reference, other unsupported-feature, and lockdown dispositions.
  Require the declared parse-phase SyntaxError on parse negatives. Record the
  first observed failure and retain the [frozen harness failures] in the release
  denominator. Report direct locked-realm guest diagnostics separately.
- Compare exact Number bits with an independent oracle that reconstructs the
  truncated integer from binary64 sign, exponent and significand using arbitrary
  precision, reduces modulo 2^32, and computes the word operation. Cover both
  zero signs, NaN and infinities, subnormals, negative fractions, the boundaries
  around 2^31 and 2^32, huge finite inputs with nonzero low bits, and exponents
  83 and 84. Include negative shift counts, counts 31, 32, and 33, sign
  extension, and unsigned widening. Run the same guest vectors on native and
  browser Wasm. Check the existing Math callers against their predecessor results.
- Trace operand reads separately from conversions using object callbacks and
  exact thrown tokens. Cover RHS read failure before left conversion, a failed
  left conversion before right conversion, and a successful NaN conversion
  followed by the RHS conversion. Exercise all six assignments on identifiers
  and both member kinds, including a computed key that would change on a second
  coercion, a Symbol-returning key, inherited getters and setters, mutation
  between read and write, nullish base, readonly targets, and a throwing setter.
  Check the precedence chain, assignment association, coalescing boundaries
  and the exponentiation unary restriction with positive and parse-negative cases.
- Compare uninterrupted and cold native Memory/SQLite runs with a pending Await
  in a binary RHS, ordinary member key, ordinary member RHS and Super member RHS.
  Mutate the key, receiver and Super home state between deliveries. Include
  rejection and try/catch/finally. For an identifier, introduce a global lexical binding
  after reading an object-backed name and before resuming the write. Check the original
  fetched value, updated lexical binding and unchanged object property.
  Resume a transferred checkpoint in the
  browser and compare exact observations, Number bits and work. Reject bad
  resume shapes or role joins and unknown or predecessor-relabeled operands,
  including unreachable instructions. Exhaust fuel before each numeric conversion,
  kernel and strict write in targeted fixtures. Exercise both unary and binary conversion
  boundaries, including the String unit debit. Distinguish guest-caught conversion errors
  from rollback on resource exhaustion. Retry at the exact budget
  and compare committed effects and fuel against the control.

[unary]: https://262.ecma-international.org/16.0/#sec-bitwise-not-operator
[shift]: https://262.ecma-international.org/16.0/#sec-bitwise-shift-operators
[binary bitwise]: https://262.ecma-international.org/16.0/#sec-binary-bitwise-operators
[compound assignment]: https://262.ecma-international.org/16.0/#sec-assignment-operators
[ToUint32]: https://262.ecma-international.org/16.0/#sec-touint32
[ToInt32]: https://262.ecma-international.org/16.0/#sec-toint32
[pinned Test262 tree]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
[frozen harness failures]: ../holes/test262-prototype-overrides.md
