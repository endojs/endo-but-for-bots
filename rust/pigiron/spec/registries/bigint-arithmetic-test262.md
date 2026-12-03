---
id: bigint-arithmetic-test262
kind: registry
target: rust
depends: [bigint-guest-arithmetic, script-bigint-arithmetic, bigint-primitive-test262, test262]
affects: [BIGINT-OPS-UNARY-1, BIGINT-OPS-BINARY-1, BIGINT-OPS-EXACT-1, BIGINT-OPS-REFERENCE-1, BIGINT-OPS-QUAL-1]
---

# Native BigInt arithmetic Test262 qualification

Use revision 380d42b73e4b386bdd4364655ca130b03c3ba735,
corpus tree SHA-256 2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0,
and the native unsharded 103,719-case inventory.
The [focused ID table](bigint-arithmetic-test262-cases.tsv) has 80 IDs,
40 strict and 40 sloppy, with SHA-256
0939ba4940bd977334d32dd39c3da999cc5c7d7ed5e3f9146ee68f53adf0d9ae.
The table sorts path followed by `#` and variant in UTF-8 byte order and ends
each ID with LF.

Select inventory rows below the following direct directories under
`test/language/expressions/`: addition, subtraction, multiplication, division,
modulus, unary-minus, unary-plus, prefix-increment, prefix-decrement,
postfix-increment, postfix-decrement and compound-assignment.
Within those directories, select if original metadata contains the exact feature
BigInt or ASCII-lowercased path contains `/bigint`.
Also select the five untagged Number controls under compound-assignment named
`left-hand-side-property-reference-topropertykey-once-*.js` for suffixes
`add`, `sub`, `mult`, `div` and `mod`.
Retain all inventoried variants for each selected path.

| Original strict ID | Body expectation or prerequisite to account for |
| --- | --- |
| `test/language/expressions/unary-minus/bigint.js#strict` | Exact negation, including zero. |
| `test/language/expressions/unary-plus/bigint-throws.js#strict` | ToNumber rejects BigInt. |
| `test/language/expressions/addition/bigint-arithmetic.js#strict` | BigInt addition. |
| `test/language/expressions/subtraction/bigint-and-number.js#strict` | Mixed numeric types throw. |
| `test/language/expressions/addition/bigint-toprimitive.js#strict` | Default-hint conversion before choosing concatenation or numeric addition. |
| `test/language/expressions/multiplication/bigint-arithmetic.js#strict` | Exact multiply. |
| `test/language/expressions/division/bigint-arithmetic.js#strict` | Signed quotient truncated toward zero. |
| `test/language/expressions/division/bigint-complex-infinity.js#strict` | BigInt zero divisor throws RangeError. |
| `test/language/expressions/modulus/bigint-modulo-zero.js#strict` | BigInt zero divisor throws RangeError. |
| `test/language/expressions/postfix-increment/bigint.js#strict` | Old BigInt result and new BigInt binding. |
| `test/language/expressions/prefix-decrement/bigint.js#strict` | New BigInt result and binding. |
| `test/language/expressions/compound-assignment/left-hand-side-property-reference-topropertykey-once-mult.js#strict` | Retained Number control for one computed-key conversion. |
| `test/language/expressions/modulus/bigint-wrapped-values.js#strict` | Preserve the original conversion and any prerequisite for BigInt wrapper construction. |

Keep the original source bytes, flags, includes, variant, reviewed exclusions
and harness selection per the inherited native runner.
Record the input identity and first actual parse, harness, application or host
outcome with phase and diagnostic.
An original with an unsupported BigInt wrapper, unrelated language prerequisite,
or earlier lockdown failure can fail before exercising this arithmetic.
Independent locked directed Script witnesses cover the node's arithmetic,
BigInt compound references, zero-divisor and mixed errors, evaluation order,
conversion and abrupt order, and the ABI's fuel and restart boundaries.
They supply no official pass claims.

Run original focused profile 46 and candidate 47 reports first.
Run complete unsharded native comparisons under the same original corpus,
inventory, harness, exclusion policy and target with the explicit 46 and 47
selectors.
Include any changed outcomes outside the focused set.
Confirm profile 45 and retained native controls under their own selectors.
Record counts and changed IDs with causal phase and preserve the full denominator.
The candidate has no release-selection, browser or conformance-rate claim.
