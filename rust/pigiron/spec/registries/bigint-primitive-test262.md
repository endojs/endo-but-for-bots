---
id: bigint-primitive-test262
kind: registry
target: rust
depends: [bigint-guest-primitive, script-bigint-primitive, test262, string-slice-code-units-test262, regexp-test262]
affects: [BIGINT-GUEST-LEX-1, BIGINT-GUEST-PRIMITIVE-1, BIGINT-GUEST-COERCION-1, BIGINT-GUEST-QUAL-1]
---

# Native BigInt primitive Test262 inventory

Use original Test262 revision 380d42b73e4b386bdd4364655ca130b03c3ba735,
corpus tree SHA-256 2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0,
and the native unsharded 103,719-case inventory.
The focused [exact case table](bigint-primitive-test262-cases.tsv) has 158
IDs in UTF-8 byte order, 79 strict and 79 sloppy. Its SHA-256 is
1a6091d3193a765bc8ed7aba73eba0f329172fce6b348e2f7079b620e9184926.
It includes every case in test/language/literals/bigint/, the BigInt typeof
case, the BigInt strict equality and inequality cases, and the three explicit
cross-feature provider cases below with their original variants.

The broader discovery set includes all native inventory rows for which original
metadata has the exact feature BigInt, the ASCII-lowercased path contains
/bigint, or the path matches any of the three provider paths.
Sort path + "#" + variant by UTF-8 bytes. Join with LF, including after the
last row. The result has 3,019 IDs, 1,509 strict and 1,510 sloppy. SHA-256 is
0a180f9402bb146e77b79887651755f7a80264459b6d8f48a297f35c411087cc.
This pins the discovery set for first-slice accounting. Whole-inventory
comparison still captures cases outside the discovery predicate.

| Exact strict ID | Expected body stage or dependency |
| --- | --- |
| test/language/literals/bigint/binary-invalid-digit.js#strict | Parse SyntaxError. |
| test/language/literals/bigint/numeric-separators/numeric-separator-literal-oil-ods-nsl-ods.js#strict | Octal with a separator between nonempty runs of digits. |
| test/language/literals/bigint/numeric-separators/numeric-separator-literal-sign-minus-dds-nsl-dd.js#strict | Unary minus applied to a decimal literal. |
| test/language/expressions/typeof/bigint.js#strict | Primitive typeof. Preserve any additional prerequisites of the original. |
| test/language/expressions/strict-equals/bigint-and-bigint.js#strict | Exact integer equality. Preserve any additional prerequisites of the original. |
| test/language/expressions/strict-does-not-equals/bigint-and-number.js#strict | Distinct numeric types. Preserve any additional prerequisites of the original. |
| test/built-ins/RegExp/prototype/flags/this-val-non-obj.js#strict | Original source SHA-256 6793c77995b663b5df1cc7e965efdbccacc97089bfb6f0eeb7fee8d812c97668. Locked directed getter rejects 4n with TypeError. |
| test/built-ins/RegExp/prototype/unicodeSets/this-val-non-obj.js#strict | Original source SHA-256 a0ecf6fd96d3ee61608a6cd200beb0ce4bedcccf5be39992779f719ab40105ff. Locked directed getter rejects 4n with TypeError. |
| test/built-ins/String/fromCharCode/touint16-tonumber-throws-bigint.js#strict | Locked directed call rejects 4n with TypeError. |

The table's parse stage identifies originals whose metadata requires parse
SyntaxError. The table's original stage requires recording the actual original
runner outcome. Report diagnostics with original case, harness and source
identities. Preserve the owner-approved frozen-prototype policy.
A harness error may emerge after a former syntax prerequisite is implemented.
Run independent locked guest witnesses from the behavior node. Those witnesses
are evidence for their public behavior and do not change original outcomes.

Run unsharded official native reports with 45 and candidate 46. Preserve IDs,
flags, includes, original source hashes, denominator and exclusions.
Report changed outcomes with their causal phase, including untagged cases.
Confirm retained profile 44 and 45 qualification controls via their own selectors.
No changes to the release runner's defaults or applicability follow from this
candidate table. Native locked witness receipts are separate from original
body, harness, and exclusion results.

## Native profile 46 original Test262 results

The executable built from `44d6be1b4` ran the unsharded inventory under profiles 44, 45 and 46.
Each report contains 103,719 unique original path and variant records.
The retained 44 and 45 case records match their respective frozen reports field for field.
The comparison preserves original flags, feature tags, includes, negative metadata,
exclusion and applicability reasons, and complete replies.
The runner used the original corpus and harness for every row.

### Complete inventory

| Native profile | Passed | Failed | Harness error | Unimplemented | Excluded | Unclassified | Timed out |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 44 | 2,535 | 15 | 32,728 | 2,885 | 64,942 | 614 | 0 |
| 45 | 2,535 | 15 | 32,728 | 2,885 | 64,942 | 614 | 0 |
| 46 | 2,633 | 15 | 33,437 | 2,077 | 64,942 | 614 | 1 |

### Focused inventory (158 original IDs)

| Native profile | Passed | Failed | Harness error | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 44 | 0 | 0 | 0 | 79 | 79 | 0 |
| 45 | 0 | 0 | 0 | 79 | 79 | 0 |
| 46 | 39 | 0 | 40 | 0 | 79 | 0 |

### Discovery inventory (3,019 original IDs)

| Native profile | Passed | Failed | Harness error | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 44 | 0 | 0 | 463 | 683 | 1,873 | 0 |
| 45 | 0 | 0 | 463 | 683 | 1,873 | 0 |
| 46 | 39 | 0 | 1,107 | 0 | 1,873 | 0 |

The [changed case ledger](bigint-native46-changes.tsv) records 809 exact IDs,
original source SHA-256 hashes, and observed phases.
The first BigInt spelling line is a source location, with an empty field when the scan
finds no standalone literal spelling.

| Code | Official outcome and exact adapter observation |
| --- | --- |
| U | Unimplemented. Reply `{"status":"unimplemented"}`. |
| H | Harness error. Reply status `harness-error` with detail `harness script 1 failed: {"harnessEvaluated":1,"phase":"runtime","status":"throw","type":"TypeError"}`. |
| P | Passed parse negative. Reply `{"harnessEvaluated":0,"phase":"parse","status":"throw","type":"SyntaxError"}`. |
| S | Harness error. Reply `{"detail":"source limit","status":"harness-error"}`. |
| T | Adapter timeout. The runner recorded no reply. |

| Scope | U to H | U to P | S to T |
| --- | ---: | ---: | ---: |
| Focused | 40 | 39 | 0 |
| Other discovery | 604 | 0 | 0 |
| Outside discovery | 66 | 59 | 1 |

All 39 focused strict parse negatives passed before harness execution.
The same numeric lexical proof also qualified 59 originals outside discovery,
covering 54 Number literal negatives and five escaped-punctuator negatives.
All 98 changed parse negatives match the original parse-phase SyntaxError expectation.
The pre-fix report recorded those originals as unimplemented.
It is a diagnostic control and contributes no rows to the final totals.

Each H row reached the unchanged original `sta.js` assignment to
`Test262Error.prototype.toString` over an inherited frozen property.
This includes the RegExp flags and unicodeSets getter cases and the String fromCharCode
provider case.
These harness outcomes contribute zero official body passes.
The [native directed guest tests](../../tests/bigint_primitive.rs) separately exercise
the locked RegExp and String behavior.

All 66 outside-discovery originals newly reaching the harness
contain BigInt literals in their bodies.
They include Set composition argument and receiver tables, RegExp primitive receiver
checks, and String, typed-array, and iterator cases.
The unchanged harness failure leaves their body behavior unobserved.

The 15 inherited failed records are unchanged.
They comprise 13 Annex B RegExp originals and two Unicode 17 identifier originals,
each with the same parse-phase SyntaxError as before.
The candidate introduces no failed records and retains all inherited passes.
The unsharded run timed out on the original
`test/language/expressions/left-shift/S11.7.1_A4_T4.js#strict` at its 5,000 ms adapter limit.
Two isolated replays with the same executable, selector and original case each reproduced
the exact earlier source-limit reply.
The unsharded count and case ledger preserve the observed timeout.

| Artifact | SHA-256 |
| --- | --- |
| Final native executable | `c553126746a3cd6ea086185282289ee5ec2007e6c376c16fe123c47721eaa955` |
| Selector and native policy | `6a8a894695c31a2d21e328ecfd11e092a1676a323dd2e9224e4efa92a6efe0d7` |
| Original harness `assert.js` | `206e274ca325eb8a652e3911c3fbd090e2480d11ed7579dc17a5d17a2360ed48` |
| Original harness `sta.js` | `1930c54af79455c484799f43e9a28e2b2f15c40d0917c9941ca54e26db243f35` |
| Full final native 44 report | `c0e073005125ceed64aadd6a9c78dd14136bc48fa9013e387d925e55cdbdb192` |
| Full final native 45 report | `0adc683b5727fdc9f5eb8875287d4af4a9900fb698f47f707bf58057f9c886b4` |
| Full final native 46 report | `29170151575d6e5187ec817062c3ccc69c4b8f0cf52cc6b3f5efbd9845f152d0` |
| Pre-fix native 46 report | `2a3efd4f022a66a8b9cbf3f5c92a9cb7c956785f0479fdfb11b8e49888dc8812` |
| Original timeout replay 1 | `020d67c461361fee7211fa10ee3b1d0d9e47268e7913b2400851e369bb63311f` |
| Original timeout replay 2 | `020d67c461361fee7211fa10ee3b1d0d9e47268e7913b2400851e369bb63311f` |
| Exact changed case ledger | `a094200f74b90a913760feef1d499b1d5268d693dd5722ff3f452a6537f6d1e1` |

At native implementation commit `44d6be1b4`, the complete locked all-features Rust
suite passed 1,135 tests with 43 ignored.
The run included fresh-process SQLite restart, rollback and replay checks.
Native library and binary Clippy checks passed with warnings denied.
The browser CLI library also compiled for `wasm32-unknown-unknown`.
