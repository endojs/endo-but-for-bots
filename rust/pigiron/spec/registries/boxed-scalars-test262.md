---
id: boxed-scalars-test262
kind: registry
target: rust
depends: [script-boxed-scalars, test262]
affects: [TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Native boxed scalar conformance shard

Use the pinned [Test262 corpus] and native strict selector.
The corpus tree SHA-256 is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The exact case IDs are the `boxed-scalars-development` array in
[the selector](../../conformance/profile.json). Its 503 sorted IDs,
encoded as UTF-8 with one LF after every ID, have SHA-256
`7bafbcb8d56dc232dee0a052e5324511abba5ca4af7fa154f035e92717e9575f`.

## Derivation and profile 22 baseline

Take every attempted variant under `test/built-ins/Boolean/` and
`test/built-ins/Number/` from the [frozen profile 22 full report].
Include constructor, prototype, constant, predicate, coercion, and currently
deferred Number methods to keep gaps visible. Preserve independent BigInt,
other feature and lockdown dispositions, and load metadata and source
directly from the pinned corpus. The 390 sloppy variants, two cross-Realm
strict cases and two runtime-compilation applicability reviews in these
directories remain in the full inventory with their original dispositions.
The exact companion IDs are the 116 entries from the [frozen profile 22
body diagnostics][profile 22 diagnostics] whose `body.type` was
`ReferenceError`. Take each ID from `official.path` and `official.variant`.
The official profile 22 row for each companion is a harness error.
Body diagnostics SHA-256 is
`6dbd5e0a611246068bbf630fe029cafb1a943a53141644cbf7ee364be29668e8`.

| Native profile 22 with the new selector | Tried | Harness error | Unimplemented |
| --- | ---: | ---: | ---: |
| Boolean | 48 | 48 | 0 |
| Number | 339 | 337 | 2 |
| Bitwise companions | 116 | 116 | 0 |
| Total | 503 | 501 | 2 |

The 503 attempted rows exactly match the original full report.
The two unimplemented variants are `Number/bigint-conversion.js` and
`Number/prototype/toFixed/toFixed-tonumber-throws-typeerror-bigint.js`.
The remaining scripts reach the pinned `sta.js`, which throws before the
test body. The fresh baseline exited with status 1.
The frozen native executable SHA-256 is
`3b3999e4ead3c41a62d82b9650b0ce2cb537442ba728595314f01aa4cf55c853`.
The fresh baseline report, available at
`/private/tmp/pigiron-boxed-scalars-profile22-baseline.json`,
has SHA-256 `de382eb1337b29045f4d727dc18a8f707dcf5e1db11929345f9dd0287f300b89`.

## Candidate qualification

Run the native release build with explicit `--script-profile 23` and
`--shard boxed-scalars-development`. Run the full selected inventory with the
same pinned corpus, selector and binary. Preserve the selector's strict
directive wrapper and unchanged official harness in both runs. Compare all
attempted shard rows with their full counterparts. Record hashes of the exact
selector, source, binary, corpus and reports, and compare against profile 22
with the same selector. Preserve the selection and metadata of all full rows.
Any changed outcome or reply must have a specific profile 23 cause.

Separately run body diagnostics on native using the unchanged strict sources,
original `assert.js` and prescribed includes, and the exact `Test262Error`
constructor from `sta.js`. This diagnostic omits the original `sta.js`
initialization and contributes zero official passes. Report matching and
changed replies for the 116 bitwise companions individually. Require direct
guest evidence for changed coercion, member lookup and wrapper behavior even
when the official outcomes are identical. For every diagnostic that still
stops, distinguish the missing independent operation, the specific frozen
assignment or mutable descriptor expectation, source/resource limits, and an
actual regression. Confirm an alleged removed unsupported feature by running
the same admitted operation, including through a first-class or aliased
function reference. Missing globals and ordinary runtime errors remain
runtime outcomes. A test that reaches an absent deferred method can throw
normally and does not prove unsupported Script syntax.

[test262 corpus]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
[frozen profile 22 full report]: ../../conformance/README.md#frozen-native-build
[profile 22 diagnostics]: ../../conformance/README.md#native-body-diagnostics
