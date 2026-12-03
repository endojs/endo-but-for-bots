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
