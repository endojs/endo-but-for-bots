---
id: numeric-globals-qualification
kind: registry
target: rust
depends: [numeric-global-native66, numeric-prefix, intrinsic-manifest-v32, test262]
affects: [NUMGLOBAL66-QUALIFY-1, NUMGLOBAL66-STATE-1, NUMGLOBAL66-WORK-1]
---

# Native numeric globals qualification

The [case ledger](numeric-globals-native66-cases.tsv) identifies all 160 strict cases by
path and SHA-256 of the original source.
The selector includes the four globals, their Number counterparts and the two staging
parseInt cases previously blocked on the missing functions.
Both profiles ran on the same optimized native Rust 1.91.1 executable on Darwin arm64.

| Harness and native profile | Passed | Test body threw | Harness or fuel error |
| --- | ---: | ---: | ---: |
| Original harness, 65 | 0 | 0 | 160 |
| Original harness, 66 | 0 | 0 | 160 |
| Own-method diagnostic, 65 | 11 | 137 | 12 |
| Own-method diagnostic, 66 | 146 | 0 | 14 |

The original harness stopped at the assignment to the inherited frozen
`Test262Error.prototype.toString` on every case.
The diagnostic changes that harness definition and preserves the original test body.
On 66, twelve cases stopped loading `propertyHelper.js` at its first `Function` lookup.
Two exhaustive parser cases exhausted the default one-million-credit host grant.
Each loops over all 65,536 UTF-16 code units.
Both passed separately with a 32-million-credit grant and a 180-second wall limit.
Eleven cases already passed on 65, and 135 additional cases passed at the default grant.

With the same adapter, deadline and grants, the 427-case Array search diagnostic kept
338 passes on both profiles.
One case advanced from the missing `isNaN` lookup to a TypeError when its next step
assigned a property to the frozen Number prototype.
All 198 Promise diagnostic records matched across profiles, including 146 passes.
All 230 original-harness RegExp modifier records matched, including 83 passes.

## Reproduction

Use the [native Test262 runner](../../conformance/README.md), the pinned corpus and
`--shard numeric-globals-development --timeout 30000`.
Run once each with `--script-profile 65` and `--script-profile 66`, then repeat both
with `--diagnose-own-method`.
To reproduce the supplementary runs, select each fuel-exhausted case by
`--case PATH#strict` with `--diagnose-own-method --engine-arg=--fuel=32000000 --timeout 180000`.

| Input | Identity |
| --- | --- |
| Test262 revision | `380d42b73e4b386bdd4364655ca130b03c3ba735` |
| Corpus tree SHA-256 | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Selector SHA-256 | `48763fe5515fc8868ce1d6f0fe8be3647b46e63827ffda7edd706b95966e4088` |
| Native adapter SHA-256 | `9d183313d27c025c2d3f19bf3eb64b47023ef380156f953a748a0f31b993d23b` |

The [native guest tests](../../tests/numeric_globals.rs) cover shared alias identity,
coercion, exact fuel boundaries, rollback and fresh-process SQLite reopen.
The [publication tests](../../tests/array_search_store.rs) stage invalid intrinsic references
in both ordinary property and bound-function records and verify that the original head survives.
