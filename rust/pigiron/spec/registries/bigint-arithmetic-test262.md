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

## Native arithmetic and restart results

The arithmetic implementation at `99df5abd1` passed 13 directed Rust tests
across `bigint_arithmetic`, `bigint_arithmetic_checkpoint` and
`bigint_arithmetic_references`.
Two additional entries in these test binaries are child-process entry points invoked
by the restart checks.
The tests exercise exact signed arithmetic, wide results, measured debit boundaries,
abrupt conversions, retained private and super receivers, and publication after rollback.
The SQLite checks save nested compound references across `await`, reopen in another
process, and compare their state, effects and strict final writes with uninterrupted execution.

The [cold SQLite Map fixture](../../tests/support/README.md#cold-bound-map-lookup-in-native-profile-47)
used one entry read, one selected value body, zero unrelated value bodies and 68 guest
fuel units at both 1,024 and 1,000,000 object keys, through normal publication.

In the official focused run the unchanged harness stops before all 40 eligible strict
bodies on both profiles.
The 40 sloppy variants keep their original exclusion.
The separately recorded `--diagnose-own-method` run reaches 29 completed bodies and
11 unimplemented outcomes on profile 47.
On profile 46 the same diagnostic reaches eight completed bodies, 27 unimplemented
outcomes and five failed assertions.
Those five are the property-key conversion controls for addition, subtraction,
multiplication, division and remainder. All five complete on profile 47.
The eleven remaining diagnostic originals exercise the object-wrapper path for BigInt.
The diagnostic uses a modified harness and supplies no official passes.

| Frozen native input or report | SHA-256 |
| --- | --- |
| Native executable | `ed866f8cefee12a34ad6d009b0b83b2ff74b805d08d618ce3ea414141e88f2da` |
| Selector and policy | `d89d3be3cce2106b2802ae60e7a9a80cac6260953904e6deab8fd1dfd5a0f17b` |
| Official focused profile 46 | `f04d95b9ae8e396eda9012e32c385e1b14ae1557ab4246ed0ddc43d063ee457e` |
| Official focused profile 47 | `76cbdcc2e826217ec9d475cbc52dac5fb1b2057a3346d897814f76ed423a1715` |
| Own-method diagnostic profile 46 | `ea744393c8ea381c3cdf9f5e8d43fdd93ed491d8bc8af4f37ccf688a08710b30` |
| Own-method diagnostic profile 47 | `40965c2a1fe61dcc6b9217c3b4772146bcc8cd9a12038a401f9d2bfe23e5f871` |
| Official unsharded profile 45 | `ea3607ebb37ea83620a2fd6b09a4cfd5f45fdbdd55a5695636f046b91b55369c` |
| Official unsharded profile 46 | `609487f87bd8f3ca88546e79cdb9cd62ce757f0ca574ccd0682aadabbd746ac2` |
| Official unsharded profile 47 | `f989cf530b017068b8384fb0722189241b4b869553702dbf30e58a2df7b5e1de` |

The final native executable produced identical case records for profiles 46 and 47 across
all 103,719 paths and variants. Each reported 2,633 passed, 15 failed, 33,438 harness
errors, 2,077 unimplemented, 64,942 excluded and 614 unclassified.
The profile 45 replay matched its previous case records exactly.
The profile 46 replay recorded the source-limit harness error on
`test/language/expressions/left-shift/S11.7.1_A4_T4.js#strict`.
The prior unsharded run had timed out on that case, and its two isolated replays
had both produced the same source-limit error.

The locked all-features native Rust run passed 1,149 tests in 163 test targets
with 45 ignored entries, counting each Cargo test target once.
It included the current and historical cold SQLite Map fixtures.
The PigIron library and binaries passed native Clippy with warnings denied
and dependency linting disabled. The broader lint invocation also linted generated
dependencies and reported collapsible conditionals in the retained lookahead matcher.
The browser CLI library compiled for wasm32-unknown-unknown.
