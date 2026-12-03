---
id: array-callback-methods-test262
kind: registry
target: rust
depends: [array-callback-methods, script-array-callback-methods, script-array-methods, test262]
affects: [ARRCB-QUAL-1, TEST262-SELECT-1]
---

# Native Array callback Test262 qualification

Use original Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`
and pinned corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The [focused inventory](array-callback-methods-test262.tsv) has SHA-256
`4f0c8e99c22cea7f7d894773a74e1e3694f1a5735d56775c18d1d6b72a09c832`.
It joins every original in the five direct Array prototype method directories
and the Array Symbol.species directory with the frozen profile 47 official
native report by path and variant. Its source hashes are from the pinned tree.
The profile 48 unsharded official report has the same 2160 focused path/variant
records, metadata and dispositions.

| Directory under test/built-ins/Array | Originals | Variants | Strict harness errors at 47 | Strict exclusions at 47 |
| --- | ---: | ---: | ---: | ---: |
| prototype/every | 218 | 433 | 215 | 0 |
| prototype/filter | 242 | 480 | 236 | 2 |
| prototype/forEach | 190 | 376 | 186 | 0 |
| prototype/map | 216 | 429 | 211 | 2 |
| prototype/some | 219 | 434 | 215 | 0 |
| Symbol.species | 4 | 8 | 4 | 0 |
| Total | 1089 | 2160 | 1067 | 4 |

The remaining 1089 variant rows are sloppy exclusions. The four strict
exclusions are the map/filter cross-realm originals recorded in the table.
Use profile 48 as the immediate native control and 49 as the candidate.
Re-run the 47 table for reproducibility and preserve the existing 48,
47 and 18 selectors independently of profile 49.
Retain the complete unsharded 103719 path/variant denominator for the 48
and 49 comparison. Report all actual changed records and attribute by phase.
Add a native `array-callback-methods-development` shard selecting these six path prefixes under existing policy. The 1067 strict
records eligible for execution at profiles 47 and 48 describe the expected
focused execution count. Keep the other 1093 focused records in the inventory
and the full run denominator. Keep the original flags,
features, includes, locale, negative and reason in reports.
Run the full original 18 Array shard and the 48 charCodeAt shard as controls.

## Executable coverage

Keep official results produced with original prescribed harness. The
known frozen inherited method failure in sta.js can prevent discovery of
body failures. Use the existing native own-method harness diagnostic with
the original test bodies in a separate report. Preserve phase, failed harness
slot, exact outcome and missing prerequisites. Treat the diagnostic
as evidence for reached bodies, without converting official harness errors
to passes. All applicable reached divergences caused by this slice block it.

Prioritize original `create-ctor-non-object.js`, `create-ctor-poisoned.js`,
`create-non-array.js`, `create-species-abrupt.js`, `create-species-null.js`,
`create-species-poisoned.js`, `create-species-undef.js`, and
`create-species.js` in both map and filter, map
`create-non-array-invalid-len.js`, and the four direct species accessor tests.
Use the cases probing length retrieval, callback callability, callback this,
sparse and inherited presence, live mutation, and early stop from all five
method directories. For each `create-species-non-ctor.js`, record harness loading separately from
the body precondition `isConstructor(parseInt)`.
The helper is declared in
`isConstructor.js`; the original body supplies `parseInt`, which remains
an unadmitted global in the profile 48 control. The precondition can fail
before the method call even when the helper loaded successfully. If Proxy, realm hosting, resizable ArrayBuffer, or another
library blocks a reached body, report the precise prerequisite, preserving
the release denominator. Cases exercising writes or deletion against locked
primordials keep the existing lockdown policy and require directed locked
attribute checks where ordinary descriptor assertions cannot apply. Do not
generalize a prerequisite to an entire method directory.

The existing native 48 leaf shows all these families' official bodies can
be masked by sta.js. Focused native diagnostics expose the old map's
`array-length` resource stop on the original large generic receiver and the
missing Array species behavior. The native inherited sparse forEach control
already visits live inherited and newly introduced indices. BigInt receiver
boxing remains an independent prerequisite.
The [directed witnesses](../nodes/array-callback-methods.md) independently
qualify typed result definition, species ordering, resource boundaries,
cross-compartment identity and persistence even when inherited harnesses fail.
