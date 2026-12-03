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
