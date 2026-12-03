---
id: string-char-code-at-test262
kind: registry
target: rust
depends: [string-char-code-at, script-string-char-code-at, string-slice-code-units-test262, test262]
affects: [STRCCA-QUAL-1]
---

# Native Test262 qualification for charCodeAt

Use the unmodified pinned corpus revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`, corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Join the [focused table](string-char-code-at-test262.tsv) to the pinned
103,719-record original inventory.
The table SHA-256 is
`e785ffa54ad15c728d3139ca4e5a45849b123825493cdfdafbbe162affec9af3`.
It contains 94 original path and variant records, including 22 source-reference originals.
The source-reference set is the UTF-8 corpus test paths matching the literal identifier
`charCodeAt` outside the direct directory, including property queries, applicability
controls and diagnostic-only mentions. It does not establish executable dependence.
The direct charCodeAt directory has 25 originals and 50 variants in the
frozen native profile 46 report.
Those variants record 25 excluded, 24 harness errors and one unclassified.
The unclassified strict `S15.5.4.5_A1.1.js` calls direct eval, a distinct
runtime source evaluation prerequisite. Retain its original disposition
until applicability is independently reviewed.

Run the 25 direct originals and interdependencies through the profile 47 and
candidate 48 selectors with original files and original prescribed harness.
Preserve the exact path, variant, original source hash, flags, features,
includes, locale and negative phase/type for each record.
Compare the full unsharded inventory across those selectors and recheck
retained 46 and 45 through their own selectors.
Report exact changed IDs with phase, failure, reply and cause. Preserve the
denominator and show all skips, exclusions, unclassified cases and blockers.
The 13 previously observed Annex B RegExp syntax and two Unicode 17 identifier
positive failures are retained as observed. No applicability change is made.

Prioritize reached `pos-coerce-err.js`, `pos-coerce-string.js`,
`pos-rounding.js`, `this-value-not-obj-coercible.js` and the borrowed receiver
cases; classify `name.js`, `S15.5.4.5_A10.js` and
`Object/getOwnPropertyDescriptor/15.2.3.3-4-64.js` against the locked descriptor policy.
Classify construction include requirements independently. Check both supplementary
surrogate reads in `language/source-text/6.1.js` and the callable property queries
in `S11.2.1_A4_T5.js` when the original bodies are reached. Track Annex B
RegExp, JSON, Intl and staging prerequisites at the actual failure site. Directed locked checks supply separate metadata, UTF-16,
coercion order, transfer and exact fuel evidence. Past original String
body diagnostics found eight profile 45 bodies calling the absent method.
The fromCharCode rows in the adjoining inventory are source-confirmed callers.
A RegExp poisoned-standard-library case also names charCodeAt; its own
primordial changes and Symbol.replace behavior need separate qualification.
String.match, replace and other RegExp prerequisites retain their own status.
The presence of a method name in a source file provides discovery evidence.

An original harness error remains a harness error in the official results.
Use independent directed guest checks to isolate compiler and native behavior
when upstream scaffolding prevents reaching it. Count every reached applicable
body divergence attributable to this method as a qualification failure.

The native runner accepts `--shard string-char-code-at-development` for the
44 strict records eligible to execute under the pinned applicability policy.
The full report also retains the 47 sloppy exclusions, two strict exclusions
and one strict unclassified direct-eval record from this table.

## Frozen native profile 48 results

The focused official profile 47 and 48 reports have identical case records.
The same 44 strict variants were selected for execution with their prescribed
harness. In each run, 43 reported harness errors and one was unimplemented.
The 43 errors came from the assignment to the inherited, frozen `toString` in
`sta.js`. The engine reported a runtime TypeError in harness script 1 after
evaluating one harness script. The other variant, RegExp Symbol.replace
`poisoned-stdlib.js`, reported unimplemented during body compilation.
Of the 94 focused inventory records, 47 sloppy variants and two strict Intl
variants were excluded, and the strict direct-eval variant remained unclassified.

The [own-method diagnostic ledger](string-char-code-at-native48-diagnostic.tsv)
records both replies for every selected strict variant. This separate run used the
same original bodies with one change to `sta.js`: the harness defined an own
`Test262Error.prototype.toString` property instead of assigning to the inherited
one. Profile 47 recorded 2 normal completions, 39 failures, 2 include errors and
1 unimplemented case. Profile 48 recorded 30 normal completions, 11 failures,
2 include errors and 1 unimplemented case. These completions are diagnostic evidence.

Twenty-eight failures changed to normal completions: 19 direct originals,
eight `String.fromCharCode` originals and `language/source-text/6.1.js`.
The last body confirms both UTF-16 units of U+104A0, `0xD801` and `0xDCA0`.
Direct improvements include exact receiver throws, borrowed calls, position
coercion and rounding, and nullish rejection. The `not-a-constructor.js` body
evaluated its original `isConstructor.js` include and passed both its
`Reflect.construct`-based probe and the direct `new` check.
`S15.5.4.5_A7.js` and `pos-coerce-err.js` gave normal completions on
both profiles. Their predicates could accept errors caused by an absent method,
so the profile 47 completions alone supplied no evidence about construction or
position coercion. Profile 48 also has directed witnesses for those operations.
The remaining changed reply was the prototype descriptor case described below.

### Focused diagnostic blockers

- `S15.5.4.5_A9.js` finds the own `length` and then throws a strict runtime
  TypeError when it tries to delete it. The locked length is nonconfigurable.
  `name.js` and `S15.5.4.5_A10.js` stop in `propertyHelper.js` before body
  evaluation. Prefix evaluation isolates its first `Function.prototype` capture,
  `var __join = Function.prototype.call.bind(Array.prototype.join)`, which
  throws a ReferenceError because the global `Function` is absent. The locked
  `name` is correct, nonwritable, nonenumerable and nonconfigurable. The
  upstream `name.js` body also expects configurable. The upstream length
  nonwritability expectation in A10 matches the locked descriptor.
- `Object/getOwnPropertyDescriptor/15.2.3.3-4-64.js` advances from runtime
  TypeError in 47, where the descriptor is absent, to the assertion throw in 48.
  Its first mismatch is `desc.writable === true`. The own descriptor contains the
  callable and is nonwritable, nonenumerable and nonconfigurable under lockdown.
- The two Annex B control escape bodies stop at distinct prerequisites.
  The first Cyrillic iteration of `RegExp-control-escape-russian-letter.js`
  throws SyntaxError at the RegExp constructor for the pattern `\\cА` before
  the unit read. The generator in
  `RegExp-invalid-control-escape-character-class.js` throws TypeError at its
  first `String.prototype.match` call before it yields a character.
- The JSON ASCII test first fails in `Object.keys(char_to_json).reverse().join("")`
  because `Array.prototype.reverse` is absent. The original prefix through the
  preceding keys and join completes. The JSON body never reaches serialization or
  the diagnostic label that evaluates `charCodeAt`.
- The String `localeCompare` canonical-equivalence body stops at its first
  `localeCompare` call, before its diagnostic formatter can read any code units.
  The two strict Intl originals remain excluded by `intl402`.
- `S11.2.1_A4_T5.js` stops at check 11 for absent `String.prototype.charAt`.
  Its later dot and bracket `charCodeAt` queries both produce `"function"`
  when exercised independently in the same locked realm.
- The staging Number and global `parseInt` cases stop at their first calls
  before any code-unit formatting. The missing `Number.parseInt` property
  causes TypeError and the missing global name causes ReferenceError.
  In `regress-455380.js` the original token-array indexing succeeds, and the
  subsequent absent `toLowerCase` causes TypeError. Replacing just that final
  conversion with the identity return allowed the same token checks to complete.
- The staging mixed nullish-receiver suite completes the seven Object methods
  and stops at the first Array method, where `Array.prototype.toString.call(null)`
  completes normally while the assertion requires TypeError. Prefix probes
  confirmed the first failing method. The String methods are later in the body.
- `poisoned-stdlib.js` uses a named capture literal, which independently
  reproduces the pre-execution unimplemented reply. Its attempted mutations of
  frozen primordials precede the Symbol.replace checks. A native probe omitting
  its named capture assertion reached a runtime TypeError on the original second
  deletion, of the locked `Array.prototype.push`. Neither observation exercised a `charCodeAt` call in this body.

No reached applicable diagnostic body showed a `charCodeAt` semantic divergence.
The original exclusion ledger retains its pending review status.

### Reproduction

Use the pinned corpus and the frozen runner, policy and executable listed below.
Run the unsharded original suite once per explicit native profile, then run the
focused original and own-method diagnostic reports for profiles 47 and 48.

```sh
for profile in 45 46 47 48; do
  node "$runner" --corpus "$corpus" --engine "$engine" --target native \
    --script-profile "$profile" --timeout 5000 --report "official-$profile.json"
done
for profile in 47 48; do
  node "$runner" --corpus "$corpus" --engine "$engine" --target native \
    --script-profile "$profile" --timeout 5000 \
    --shard string-char-code-at-development --report "focus-$profile.json"
  node "$runner" --corpus "$corpus" --engine "$engine" --target native \
    --script-profile "$profile" --timeout 5000 \
    --shard string-char-code-at-development --diagnose-own-method \
    --report "diagnostic-$profile.json"
done
```

Run on Darwin arm64 with Node v22.23.4 and the native dev executable built with
`cargo build -p pigiron --bin pigiron-test262 --features conformance-cli --locked`.
The selector hash covers the bytes of `test262.mjs` followed by `profile.json`.
The TSV contains the diagnostic outcomes and replies. Join it by path and variant
to the pinned focused inventory for the original source SHA-256 and frontmatter.

| Frozen native input or report | SHA-256 |
| --- | --- |
| Native executable | `04bbfe4cf287bc83bba4f379d104686cdf08881ba76b4dbfe96350139624985e` |
| Selector source | `75a7429a35f9990ec616e11c8689556baa8c66c90af9dfe38d94e86a8f974088` |
| Selector policy | `c8aee7d8f7d86fb10f7b96823e03885f7113f0991b007d0c60b0efde17382df6` |
| Official focused profile 47 | `231fe184939b841ca54d365d5a784c2ef121854aa5efe5e23cd9d1ec8b9ea41f` |
| Official focused profile 48 | `3912b905d6bed793cbf03386f8667174ffdc7247ce5f875466c78733e970ddeb` |
| Own-method diagnostic profile 47 | `447fb15d9e342141414622a49f142a4749a64e3a216aef9343f6a8a8f40adbfc` |
| Own-method diagnostic profile 48 | `756f19574d98ba387513b5cc19cf5374e51fdff10dd19fc6a9b2e0937ab1994c` |
| Combined selector and policy | `f74fd3318dca076cb5acf8debc7e6419dd1f4fc114a735b7c9587816cadf7e31` |

### Official unsharded comparison

Each profile selected its own native execution tuple and retained all 103,719
pinned original path and variant records.

| Profile | Passed | Failed | Harness error | Unimplemented | Excluded | Unclassified | Timed out |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 45 | 2,535 | 15 | 32,727 | 2,885 | 64,942 | 614 | 1 |
| 46 | 2,633 | 15 | 33,438 | 2,077 | 64,942 | 614 | 0 |
| 47 | 2,633 | 15 | 33,438 | 2,077 | 64,942 | 614 | 0 |
| 48 | 2,633 | 15 | 33,438 | 2,077 | 64,942 | 614 | 0 |

No records were skipped or left unexecuted, and no case reported an adapter
exit-signal diagnostic. The runner uses SIGKILL for its timeout path.
Case-by-case comparisons preserved each path, variant, frontmatter and
applicability reason. The profile 46 and 47 reruns each match their historical
report exactly at the case-record level. Every profile 48 case record equals
its profile 47 counterpart. There are zero official deltas attributable to
the new method. The unsharded run makes no target conformance claim.

The only historical replay delta is on profile 45 at
`test/language/expressions/left-shift/S11.7.1_A4_T3.js#strict`.
The historical result was `harness-error` with
`{"detail":"source limit","status":"harness-error"}`.
The concurrent unsharded run recorded `timed-out` with no adapter reply or
phase. Two isolated official replays with the same timeout both returned the
historical source-limit reply. The unsharded report preserves the timeout.
The separate predecessor source-limit finding on
`test/language/expressions/left-shift/S11.7.1_A4_T4.js#strict` remains a
source-limit harness error on all four profiles.

All 15 previously observed failures persist with the same reply
`{"harnessEvaluated":0,"phase":"parse","status":"throw","type":"SyntaxError"}`:
13 Annex B RegExp originals and the two Unicode 17 identifier originals.
The 64,942 exclusions retain their original case reasons.
The 614 unclassified records retain 612 runtime-compilation applicability
reviews, one mixed-runtime-compilation review and one realm-eval fixture review.
Profile 48 preserves 33,383 `sta.js` harness errors, 53 source-limit errors and
two artifact-limit errors.

| Official report or replay | SHA-256 |
| --- | --- |
| Profile 45 | `ac2c379ad9f044d3bbe370a119586fc08bfbf9d2b2e7138ba692579474ca3f32` |
| Profile 46 | `8359c14f4ed4a88a4419157067ce3f2c45c468820987288382e9e7054bec6dce` |
| Profile 47 | `6d1da713b5be1570549517fedd0c50b7004f1f4b8a48b01b5304dd8c4a6101d4` |
| Profile 48 | `9e9925751994b970c310e89bff96bad512c3ed10155c8432d667e3ed59715965` |
| Historical profile 45 | `ea3607ebb37ea83620a2fd6b09a4cfd5f45fdbdd55a5695636f046b91b55369c` |
| Historical profile 46 | `609487f87bd8f3ca88546e79cdb9cd62ce757f0ca574ccd0682aadabbd746ac2` |
| Historical profile 47 | `f989cf530b017068b8384fb0722189241b4b869553702dbf30e58a2df7b5e1de` |
| Profile 45 isolated replay, both copies | `a5d8fd6e6d469fd6b1b57afecff6129689ca3656294b33be2f51ef36e17595f6` |
