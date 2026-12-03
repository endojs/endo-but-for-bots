---
id: string-slice-code-units-test262
kind: registry
target: rust
depends: [string-slice-code-units, script-string-slice-code-units, regexp-test262, regexp-test262-lookahead-v2, test262]
affects: [STRCU-QUAL-1]
---

# Native Test262 selection for String slice and code-unit construction

The [exact case table](string-slice-code-units-test262.tsv) joins all native
release-inventory variants of the 55 originals in the two direct String
directories to the frozen native profile 43 full report.
It includes 110 IDs, with 55 excluded, 53 harness errors, one unimplemented,
and one unclassified in that run.
The pinned Test262 revision is `380d42b73e4b386bdd4364655ca130b03c3ba735`.
Corpus tree SHA-256 is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The table SHA-256 is
`13642149ea6ed1daa9cf3ce59a7fe15116c0bdcd9a3b736ab7491b9b0559eebb`.
The whole-release denominator remains 103,719 and predecessor selectors retain
their inherited applicability and classifications.
The profile 43 table remains the frozen reference for those 110 IDs.
Qualify profile 45 against its immediate predecessor 44 as well, using the
[lookahead and numeric backreference registry](regexp-test262-lookahead-v2.md).
Retain the native 44 witness outcomes, including the distinction between
parse negatives, harness gates and independent native guest execution.

Before selecting the candidate tuple, run the official native runner with original files and
their prescribed harness, comparing the exact IDs and original source hashes.
Compare the complete profile 45 report with the complete profile 44 report.
Account for each changed result by stage and cause, including originals outside
the direct String directories, and reproduce retained reports through their
original selectors.
Add a new shard only if it preserves the whole denominator, original flags and
all exclusion and unclassified accounting.
Prioritize these original strict body witnesses when they are executable:

| Exact ID | Coverage |
| --- | --- |
| `test/built-ins/String/prototype/slice/this-value-not-obj-coercible.js#strict` | Nullish borrowed receivers. |
| `test/built-ins/String/prototype/slice/this-value-tostring-throws-symbol.js#strict` | Abstract ToString rejects Symbol. |
| `test/built-ins/String/prototype/slice/this-value-tostring-throws-toprimitive.js#strict` | Receiver primitive-conversion throw. |
| `test/built-ins/String/prototype/slice/S15.5.4.13_A3_T4.js#strict` | Generic receiver with an ordinary toString method. |
| `test/built-ins/String/fromCharCode/S15.5.3.2_A2.js#strict` | Empty argument list. |
| `test/built-ins/String/fromCharCode/S9.7_A3.1_T3.js#strict` | Boxed and primitive String coercion with modulo conversion. This original uses charCodeAt, a separate prerequisite. |
| `test/built-ins/String/fromCharCode/touint16-tonumber-throws-valueof.js#strict` | ToNumber abrupt conversion. |
| `test/built-ins/String/fromCharCode/touint16-tonumber-throws-bigint.js#strict` | Unimplemented BigInt prerequisite in the profile 43 baseline. Keep the ID applicable while its required BigInt feature is unavailable. |
| `test/built-ins/String/prototype/slice/not-a-constructor.js#strict` | Missing construct capability. |
| `test/built-ins/String/fromCharCode/not-a-constructor.js#strict` | Missing construct capability. |

Keep descriptor and mutation cases in the table. The `name.js` cases can
expect mutable ECMAScript descriptors and
`test/built-ins/String/fromCharCode/S15.5.3.2_A4.js#strict` deletes the frozen
method. Attribute locked-policy outcomes separately from body defects.
Use independent locked directed checks for exact metadata and construct errors.
Test262 originals supplement the directed coercion-order, lone-surrogate, fuel
and ABI witnesses in the [native behavior node](../nodes/string-slice-code-units.md).

## RegExp dependency witnesses

The first two development diagnostics below failed with the prerequisite call
present in the original body. Their upstream expected results follow from the
originals and pinned clauses. These outcomes are candidate regressions for a
successor and do not establish official passes.

| Exact ID | Dependency |
| --- | --- |
| `test/built-ins/RegExp/match-indices/indices-array-matched.js#strict` | Uses String slice with the reported UTF-16 indices. |
| `test/language/literals/regexp/u-null-character-escape.js#strict` | Uses fromCharCode(0) to build the actual NUL input. |
| `test/built-ins/RegExp/character-class-escape-non-whitespace-u180e.js#strict` | Audit witness uses fromCharCode for U+180E. |
| `test/built-ins/RegExp/character-class-escape-non-whitespace.js#strict` | Audit witness builds each input by fromCharCode. |
| `test/built-ins/RegExp/S15.10.2.10_A2.1_T1.js#strict` | Audit witness constructs control-escape patterns and input using fromCharCode. |
| `test/built-ins/RegExp/S15.10.2.10_A2.1_T2.js#strict` | Audit witness constructs control-escape patterns and input using fromCharCode. |

Other co-dependent originals, such as the RegExp escape, Annex B, and
lookbehind cases, still need their own feature classification.
Maintain the existing diagnostic and official distinction. Keep the original
harness and native property graph. Treat runtime eval capability and authority
as separate guest work with its own qualification.

`test/built-ins/String/prototype/slice/S15.5.4.13_A1_T5.js#strict` remains
unclassified for runtime compilation applicability. The BigInt row retains
its distinct unimplemented qualification in the profile 43 baseline.

## Native profile 45 results

The native run at `6010a0b97` reproduced the complete case records for
profiles 42, 43 and 44 through their original selectors.
All 103,719 profile 45 records matched profile 44, including their replies.
The official run recorded 2,535 passes, 15 failures, 32,728 harness errors,
2,885 unimplemented, 614 unclassified and 64,942 excluded.
The 110 direct String variants kept the baseline classifications above.
The original strict harness assigns to an inherited frozen method before
it reaches the 53 otherwise eligible String bodies.

| Artifact | SHA-256 |
| --- | --- |
| Native executable | `185dcec7d2d4e9350c5f0ee938e060a5252792e62cdba01f8089fe470d721ee6` |
| Selector | `705d74e3fc1fefe2ab17980cf87b4c7ad0f9cac9aecc3424c2314d81033d3de1` |
| Full native profile 45 report | `0ca52ddec794103b2e09b570cc4571c349084a1cae366354b4e985e68c4a47ea` |

A separate diagnostic defined the harness error formatter as an own method
and executed unchanged bodies with their prescribed includes.
Of the 53 direct String cases, 37 completed on profile 45 and four on profile 44.
Eight profile 45 bodies called the unavailable `String.prototype.charCodeAt`.
Five attempted to delete or override locked properties, and three stopped during
initialization of the additional property helper.
Of the six RegExp dependency witnesses above, three completed on profile 45.
The NUL witness reached String match, and the two whitespace witnesses reached
String replace. All six had thrown on profile 44.
These diagnostic outcomes are excluded from official passes.

The [guest tests](../../tests/string_code_units.rs) exercise conversion hooks,
abrupt completion, debit boundaries, a 65,536-argument call and 20,480 binary64 encodings.
The [checkpoint tests](../../tests/string_code_units_checkpoint.rs) exercise shared
method identity, selected predecessor records, fresh-process reopen and transfer.
At zero and one credit below the measured delivery cost, the pending resolver
remained available and the failed attempt published no output.
At the exact budget the restored delivery published four ordered payloads
containing 42, 70, 83 and 1, matching uninterrupted execution and its final guest heap.
SQLite separately preserved the consumer's imported head history.
The full native `cargo test --locked --offline -p pigiron --all-features` run
passed 1,109 tests and reported 40 ignored entries across 154 test targets.
The focused tests launch the fresh-process helpers explicitly.
