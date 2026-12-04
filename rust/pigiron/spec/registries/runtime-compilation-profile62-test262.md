---
id: runtime-compilation-profile62-test262
kind: registry
target: rust
depends: [test262, aot, realm]
affects: [TEST262-SELECT-1, TEST262-REPORT-1]
---

# Profile 62 Test262 runtime-compilation applicability review

## Inputs and status

The native profile 62 report contains 614 unclassified variants, all strict.
Of those, 612 have the generic runtime-compilation review reason and two have explicit
mixed-case reasons.
The input report, `pigiron-strict62-full.json`, has SHA-256
`17904aa67370977c061c9b30da2071c8d6bb62a7d766ee3e07c2985447b02a99`.
Its selector SHA-256 is
`85528f864bcbac9a8ae8f6807c3c2af202cd3ffff0987e5c36a0192882406b3b`.
Use the original Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus
tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

The [review ledger](runtime-compilation-profile62-test262.tsv) covers 57 exact variants.
Its SHA-256 is `793ee5d78f355e3d4b5392a30d539f177b774ba3fe03ae1d16351c84af5e3228`.
Each row carries the SHA-256 of the original source bytes, the original disposition and
reason, and a case-specific proposal for independent review.
A second reviewer checked each original source, all includes and the full corpus hash.
Both reviews agreed on 46 whole variants requiring guest runtime compilation.
The selector now applies those 46 exact rulings.
The input report preserves the earlier dispositions.
The revised selector SHA-256 is `37b44cce1d2a23ef938d5df87a9adc85edae17fbaa0e33d4d390e3d1ac815be7`.
The new inventory contains 64,988 exclusions, 568 unclassified variants and the same
38,163 selected variants.
Comparison by case ID and variant verified that exactly the 46 reviewed rows changed.

| Status | Strict variants |
| --- | ---: |
| Reviewed exclusion under the existing runtime string compilation rule | 46 |
| Source reviewed, mixed applicability left open | 11 |
| Pending individual source review | 557 |
| Unclassified in the authoritative baseline | 614 |

## Applicability rule

The [conformance contract](../nodes/test262.md) selects ES2025 strict Script by default.
The [AOT decision](../decisions/aot-artifact.md) defers guest runtime source compilation,
and the [locked Realm](../decisions/realm-capabilities.md) omits global `eval` and `Function`.
A parse failure required by a runtime call to either capability still depends on that
capability.
A parse failure in the original Script is judged during AOT compilation.
The selector's textual check can match an ordinary property or a string.
Read the original source and any relevant harness before proposing a ruling.
Use the existing exact-variant review mechanisms after independent review and retain the
original source and harness bytes.
Missing implementation and harness failures supply no basis for an exclusion.

All 46 applied exclusions have a source-proven dependency on runtime compilation,
including lexical checks whose tested source occurs only within runtime strings.
No blanket filename, directory, or feature rule follows from the review.
The four cases where the text marker occurs only inside source strings were inspected
through their actual call paths.
Two alias global eval as `ev` and two use dynamic compilation via the pinned
`sm/non262-strict-shell.js` include.
The include routes parsing predicates through `Function(code)` and the `returns`
predicate through eval.

The original `test/built-ins/Reflect/apply/arguments-list-is-not-array-like-but-still-valid.js#strict`
should be excluded with reason `runtime-string-compilation`, subject to independent review.
Its unconditional `new Function()` constructs the first essential argument-list fixture.
It runs before the ordinary object, boxed number and boxed boolean checks, and the final
counter assertion requires all four calls.
An ordinary function can exercise the corresponding in-profile `Reflect.apply` operation
in a separate native witness, as specified in [Reflect call qualification](reflect-call-test262.md).
The witness gives no execution result for the original variant.
The AggregateError case likewise invokes `new Function()` before constructing any Proxy
newTarget used by its fallback assertions.

## Lexical coverage and unresolved mixed sources

Standalone lexical controls remain applicable under the same profile.
Examples below use their existing native outcomes from the pinned report.

| Original case ID | Source oracle | Baseline |
| --- | --- | --- |
| `test/language/comments/hashbang/function-body.js#strict` | The original function body contains a forbidden hashbang, with parse-phase SyntaxError metadata. | passed |
| `test/language/comments/hashbang/line-terminator-line-separator.js#raw` | A literal U+2028 terminates the original hashbang comment. | unimplemented |
| `test/language/white-space/mongolian-vowel-separator.js#strict` | A literal U+180E between `var` and `foo` triggers a parse-phase SyntaxError. | unimplemented |
| `test/language/literals/string/line-separator.js#strict` | The source StringLiteral itself contains U+2028. | harness-error |
| `test/language/literals/string/paragraph-separator.js#strict` | The source StringLiteral itself contains U+2029. | harness-error |
| `test/language/expressions/function/name-eval-strict.js#strict` | The binding identifier `eval` occurs in the original parse-negative function expression, with no invocation. | passed |

The 11 retained reviews have separate in-profile assertions alongside assertions using
out-of-profile capabilities.
The eight line-terminator variants contain standalone arithmetic or comparison checks
before their eval checks for U+2028 and U+2029.
The Object toString case checks source-defined functions before its dynamic function cases.
The two staging species cases additionally use foreign eval, and Array species requires
foreign intrinsic behavior and local direct eval.
The independent review also found that these complete originals require runtime compilation.
Eleven variants with both local and dynamic assertions remain flagged in this selector revision.
They require a per-case account of their in-profile coverage alongside the whole-variant ruling.
There is no need to edit the upstream fixtures to continue the review.
