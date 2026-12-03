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

## Measured native focused qualification

The native reports use pinned Test262 revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`, corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`,
selector SHA-256 `4abb1b8d9a0976e024fda5696dbd42c796fe2ae351044568bee41dfaa988b8a4`,
and adapter SHA-256 `67210a95f2a1ab9f5a68c674570935abc1df0face130e40e22a906d073d98b6a`.
Each report uses Darwin arm64, strict-core-v1 and a 5,000 ms case timeout.
The exclusion ledger remains unreviewed and target conformance is unclaimed.

### Official focused reports and controls

All three official callback reports contain the same 103,719 path/variant keys
and identical full case records, including metadata, reasons, and replies.
There are 64,942 excluded, 37,096 unexecuted, 614 unclassified and 1,067 harness errors.
The 1,067 eligible focused strict cases all stop at harness slot 1, `sta.js`,
with a runtime TypeError on the inherited locked method assignment.
The other 1,093 focused records are exclusions, comprising 1,089 sloppy variants
and four strict map/filter cross-realm originals.
The named shard left 37,096 cases unexecuted.
The subsequent unsharded native run compared all 103,719 records on profiles 48 and
49 with the historical profile 48 report. All records matched across the three runs.
Each reported 2,633 passes, 15 failures, 33,438 harness errors, 2,077 unimplemented
cases, 64,942 exclusions and 614 unclassified cases.
The full reports for profiles 48 and 49 have SHA-256
`09baa3eb3e111dad9295cd61a781b0e7d209cbcff2e8a063ce8ee0afe2931610` and
`50706da2fc53f9c13ddff8a52384ecd87c182b402c17e921a87e376538b1e292`.

The profile 49 charCodeAt control has 43 harness errors and one unimplemented
case, with all 103,719 case records equal to the earlier official profile 48 control.
The profile 18 Array control has 258 harness errors and five unimplemented
cases, with all 263 executed records equal to the historical official profile 18
control. In the broader denominator for that historical comparison, current
policy changes 201 unexecuted and eight unclassified records to exclusions and
changes the exclusion reason of three other records.

### Own-method diagnostic

The diagnostic changes the inherited assignment in `sta.js` to an own data
property definition and runs the same selected originals.
Diagnostic outcomes are separate from official outcomes.

| Family | 48 passed | 48 failed | 48 harness error | 49 passed | 49 failed | 49 harness error |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| every | 8 | 200 | 7 | 175 | 32 | 8 |
| filter | 9 | 219 | 8 | 185 | 42 | 9 |
| forEach | 149 | 29 | 8 | 149 | 29 | 8 |
| map | 154 | 43 | 14 | 160 | 42 | 9 |
| some | 9 | 199 | 7 | 174 | 33 | 8 |
| Symbol.species | 0 | 1 | 3 | 1 | 0 | 3 |
| Total | 329 | 691 | 47 | 844 | 178 | 45 |

All 329 passes are retained. There are 510 failures and five harness errors
that become passes, and no lost pass. A further nine replies change from body
TypeError to body ReferenceError, with no outcome change. Across every, filter
and some, these are the generic Function receiver cases and callback-result
cases using Date and JSON. Frozen-adapter probes confirm all three bindings
are unadmitted.

Three originals move from body TypeError to fuel-exhaustion harness error.
One further original changes its harness error detail from array-length
resource exhaustion to fuel exhaustion.

| Original under `test/built-ins/Array/prototype` | 48 diagnostic | 49 diagnostic |
| --- | --- | --- |
| `every/15.4.4.16-7-c-ii-2.js` | Runtime TypeError | Fuel exhausted |
| `filter/15.4.4.20-9-c-ii-1.js` | Runtime TypeError | Fuel exhausted |
| `some/15.4.4.17-7-c-ii-2.js` | Runtime TypeError | Fuel exhausted |
| `map/15.4.4.19-8-c-ii-1.js` | Array-length resource exhaustion | Fuel exhausted |

Each original creates a sparse Array by writing index 999999 and expects
traversal through length 1,000,000. Frozen-adapter replays reproduced all
eight original outcomes. Shortening the index to 999 in independent scratch
probes makes all four profile 49 bodies pass. Per-index debits, including
holes, exhaust the adapter's one-million-fuel script allowance on the originals.
These are reached resource stops, reported without implying semantic completion.

### Species and other prerequisites

The original `Symbol.species/return-value.js` passes at 49. The three
remaining direct species originals stop at the first additional harness,
`propertyHelper.js`, with runtime ReferenceError. Prefix replays locate
its first failure at the capture of `Function.prototype.call.bind(Array.prototype.join)`
because `Function` is unadmitted.

For map and filter, the original `create-ctor-poisoned.js` cases first pass
at 49. Both `create-non-array.js` cases pass at 49, and map already passed at
48. The original `map/create-non-array-invalid-len.js` moves from
array-length resource exhaustion to pass.
The `create-ctor-non-object.js`, `create-species-abrupt.js`,
`create-species-null.js`, `create-species-poisoned.js`,
`create-species-undef.js` and `create-species.js` cases in both methods
stop at strict assignments to a locked inherited `constructor` before the
calls under test. Substituting only explicit own data property definitions
in separate frozen-adapter replays makes all twelve bodies pass. The same
substitution allows four more original map/filter bodies to reach and pass
their non-extensible and non-configurable result-definition checks.
The two `create-species-non-ctor.js` originals load `isConstructor.js`
successfully, then stop at `isConstructor(parseInt)` in the body.
The five Proxy originals reach an unadmitted `Proxy` binding.
The four cross-realm originals are strict exclusions under the existing host policy.

The 45 diagnostic harness errors comprise 20 cases including
`propertyHelper.js`, five including `testTypedArray.js`, 15 including
`resizableArrayBufferUtils.js`, and five fuel stops.
The additional typed-array harnesses fail before the original bodies reach
Array operations. `testTypedArray.js` starts by reading unadmitted
`Float64Array`; `resizableArrayBufferUtils.js` reads unadmitted `Int8Array`
in its required constructor list. The attached table preserves precise slot details.
The original diagnostics and directed locked-attribute, typed definition and
cross-compartment witnesses report different execution scopes. Other legacy
originals attempt writes, deletions or definitions on locked Array, Boolean and
Number prototypes or on Math during setup or cleanup.

### Evidence files

The [focused case table](array-callback-methods-profile49-test262.tsv) joins
all 2,160 records to the pinned source digests from the focused inventory and
preserves original flags, features, includes, locale and negative metadata.
It records the shared official outcome, reason and adapter reply and each
diagnostic outcome and reply by key. Empty diagnostic fields indicate the
variant was not eligible for the separate diagnostic run.
The table SHA-256 is
`a5a25bc78f67e2ac8dfa41652aebb92e4886f746db13b60ad1564c90ff1cf394`.

| Report | SHA-256 |
| --- | --- |
| `18-array-methods-development-official.json` | `0bf97c19b918bd1207dad39a4347746d5cbfdcceb79d6eea78b4b3cabc2c640d` |
| `47-array-callback-methods-development-official.json` | `b20cf03ce17096370bc0a92d69a0d2f841f1511a710d45f28146dd99b2505069` |
| `48-array-callback-methods-development-diagnostic.json` | `171c413767d0c99b7da4b6c2e9504da0b96854d74f80e7f4544ee112a9b4e135` |
| `48-array-callback-methods-development-official.json` | `31c4cd614a5e9600c83634d57e42e67817194dd88ff6731ab0f397768ab29a0c` |
| `49-array-callback-methods-development-diagnostic.json` | `a8ff27b1f36e3911555e491be09ba3cbd895910f7200bdb8ea95587880691131` |
| `49-array-callback-methods-development-official.json` | `55b10c48258e1d6f8194849bd4d2870145273980e3f21451d94ee0bd6298af73` |
| `49-string-char-code-at-development-official.json` | `9e1131c8ab11f88052d6e3a11a31eb6c29bc9f332546604df227d36837858baa` |
