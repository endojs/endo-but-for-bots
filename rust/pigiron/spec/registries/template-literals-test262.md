---
id: template-literals-test262
kind: registry
target: rust
depends: [script-template-literals, script-promise-combinators, test262, sqlite, browser, test262-template-promise-helper]
affects: [TEST262-SELECT-1, TEST262-RUN-1, TURN-QUIESCENCE-1, AOT-RESTART-1, BROWSER-PARITY-1]
---

# Template literal qualification

## Exact Test262 inventory

Use the [pinned revision](../sources.json)
`380d42b73e4b386bdd4364655ca130b03c3ba735` and inventory tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Register `template-literals-development` with the following strict IDs, including the
whole applicable tagged and untagged directories. Prefixes below are relative to `test/`.
All ordinary strict/sloppy variants are counted separately.

| Path or path match | Total variants | Strict selected | Sloppy excluded | Other outside profile |
| --- | ---: | ---: | ---: | ---: |
| `language/expressions/template-literal/` | 114 | 56 | 57 | 1 |
| `language/expressions/tagged-template/` | 48 | 17 | 23 | 8 |
| `annexB/language/expressions/template-literal/` | 2 | 1 | 1 | 0 |
| `language/expressions/optional-chaining/early-errors-tail-position-*` containing `template-string` | 16 | 8 | 8 | 0 |
| `language/expressions/assignmenttargettype/*templateliteral.js` | 12 | 6 | 6 | 0 |
| `language/expressions/yield/rhs-template-middle.js` | 2 | 1 | 1 | 0 |

The 89 strict IDs above, sorted in `test/...#strict` form, each followed by LF, have
SHA-256 `655920267d5686b667f4796f5966caa4463049431b76ea513c7d73b6e94ae2ce`.

Keep all source and harness files unmodified. The Annex B path's strict case is a
negative asserting the strict early error. The twelve assignment-target variants
exercise three template-result forms with and without grouping. All eight strict
optional-chain cases must produce a parse-phase SyntaxError, including sequences
that would be valid if the newline inserted a semicolon. The generator case uses
the combined lexical goal after a bare yield and must pass on an ordinary strict run.

Record the exact out-of-slice strict IDs and scope reasons as follows.

| Path relative to `test/language/expressions/` | Reason |
| --- | --- |
| `template-literal/mongolian-vowel-separator-eval.js` | Compiles new source through eval. Keep the non-eval counterpart selected. |
| `tagged-template/cache-differing-expressions-eval.js`, `tagged-template/cache-identical-source-eval.js`, `tagged-template/cache-eval-inner-function.js` | Require fresh runtime Parse Nodes from direct eval. |
| `tagged-template/cache-differing-expressions-new-function.js`, `tagged-template/cache-identical-source-new-function.js` | Require runtime Function construction from source. |
| `tagged-template/cache-realm.js` | Uses the already excluded `$262.createRealm` host capability. Compartments share a Realm and cannot substitute for this host API. |
| `tagged-template/tco-call.js`, `tagged-template/tco-member.js` | Require proper tail calls. The existing inherited call-stack boundary is unchanged. |

Both proper-tail-call cases remain selected in the full ES2025 release inventory.
Only the template development shard omits them.
Review any changed applicability using the exact strict case ID. Apart from the named
scope cases, this registry makes no exclusion based on the presence of another feature,
a harness result, a similarly spelled path, or observed failure. Keep adjacent
`language/expressions/new.target/value-via-tagged-template.js` separately reported under
the existing new.target boundary, and the 30 strict `built-ins/String/raw/` cases under
the independent String.raw intrinsic boundary. The 17 module top-level await
`*template-literal.js` files, dynamic-import companion and staging cases retain their
independent disposition. Scan the full corpus for newly compiling cases outside the
shard, including harness uses. Report the exact strict IDs and status changes.

## Native acceptance

Run the official native shard and full strict reports with the same corpus, selector
and harness for 29 and 30. Require the official selected template shard to pass and to
match the same cases in the official full profile 30 run. Report wrong phases, body
failures, harness failures and locked-primordial assumptions separately. Use the inherited
historical tuples as controls, including 29 plain and consumer, and verify that profile 30
can read only its corresponding saved artifact, profile and grants. Reduced-harness
diagnostics and external engines supply neither acceptance nor compatibility evidence.

Use the original `harness/promiseHelper.js` with byte SHA-256
`76cf933b2a7069dc22fcff70d6d4f082ab777b3485e08b79ab4d6a18aef9df9c`.
Re-run the official strict Promise combinator shard and the existing Promise paths
using that include. Record before and after outcomes and which failures move beyond
harness compilation. Independently run the unchanged include through the normal native
strict harness with its assertion dependencies and require a call to checkSettledPromises
over one fulfilled and one rejected entry, supplying a nonempty message to exercise
all interpolated paths. Through the standard parse-only request, require the exact
SyntaxError diagnosis for an untagged invalid escape, an optional-chain tag and an
invalid assignment target. Reject Unsupported as evidence for those early errors.
Require parse success for `` (0)`p${0}`; `` and distinguish its execution-time TypeError.

Use native acceptance with an actual SQLite file and distinct processes for checkpoint
proof. Provision two authorized compartments in one isolate with the exact same compiled
Script grant, as well as a compartment with no grant. Run the shared Script in the first,
retain cooked and raw references, and close the process. In a fresh runtime-only process,
evaluate the same admitted artifact in the second, compare the returned references to
the first via already-authorized references, and inspect descriptors. Exercise the same
site through multiple closures from one function body, distinct sites in that body,
different functions at the same function-relative instruction offset and distinct
artifacts with equal template text. For the latter, compile the same Script with a
trailing comment added. Confirm that the two instruction positions coincide and that
changing exact source yields different artifact digests and different template objects.
Include a fresh isolate control and keep its independent Realm and grant space separate. Prove unauthorized compartment and guest grant requests
do not resolve cached code. Repeat top-level execution and closure invocation both before
and after reopen through the two compartment contexts. Use a redeclaration-safe top-level
source such as an expression with an endowed tag. A transient in-memory cache or a
new SQLite file with seeded fixture state cannot provide checkpoint evidence.

Suspend a tagged site after obtaining the tag and object and evaluating one substitution.
Use a promise and separately a generator with bare yield, preserving a log of exact
side effects and strong aliases to the first substitution. Close and reopen with SQLite.
Resume with fulfillment or next in one fixture, rejection or throw in another, and
generator return inside try/finally in a third. The normal path calls only the originally
loaded tag with the exact receiver, cached object and values in order. Catch or finally
gets the inherited completion. No earlier expression, lookup or getter runs again.
For untagged templates, use the same suspension tests with a coercion hook logging the
String hint before the suspended substitution. Finish with ordinary string assembly
and preserve standard finally ordering.

Use a caught tag/substitution throw to exercise a cache that remains staged in a
successful delivery. Induce fuel or storage failure independently before lookup, each
allocation, each index, each integrity point and the site write. Reopen and verify retry
allocates and publishes the same complete pair as an uninterrupted control, with no
allocations, outputs or site left by a failed attempt. Compare a one-site cold hit with
one among many unrelated sites, and record exact read counts and logical fuel.
Mutate artifact metadata, control-flow joins, a suspended String slot, cache width,
object kind and explicit transfer point shape one at a time. Require rejection at
the applicable validation boundary.

After native acceptance, run the matching strict browser shard and real Wasm
native-to-browser-to-native checkpoint transfer. Retain both cooked and raw aliases
and a suspended substitution across the transfer. Compare identity relationships,
descriptor observations, ordered output and logical schedule with the native controls.
Record corpus, runner, selector, native and browser artifact digests.

## Frozen native results

The source archive comes from commit `9f35bebe9ab76621a074885193a97789f3ef01f3`.
The native release executable was built offline with the locked Cargo dependencies.
Both profiles used that executable, the same selector and the pinned corpus on
Darwin ARM64 with Node 22.23.4.
The reports and read-only executable are in `/private/tmp/pigiron-template30-final.sX2oG3CV`.
Each runner invocation exited with status 1 and recorded zero timeouts at 5,000 ms per case.
The official conformance gate remains unsatisfied.

| Official scope | Profile | Attempted | Passed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full | 29 | 38,163 | 558 | 20,974 | 16,631 |
| Full | 30 | 38,163 | 589 | 21,173 | 16,401 |
| Template shard | 29 | 89 | 0 | 0 | 89 |
| Template shard | 30 | 89 | 31 | 58 | 0 |
| Promise combinator shard | 29 | 198 | 0 | 151 | 47 |
| Promise combinator shard | 30 | 198 | 0 | 189 | 9 |

The frozen full profile 29 matches the [prior profile 29 qualification][prior-29]
across all 103,719 inventory records except eight reviewed strict selection changes.
Those entries move from unclassified to the existing runtime string compilation exclusion.
The current selector therefore reports 64,942 excluded and 614 unclassified variants in
both full runs with the same attempted denominator as the prior qualification.
Across the two new full reports, the 230 changes consist of 31 expected parse-negative passes
and 199 newly compiled cases that fail at the unchanged `sta.js` step.
Of the latter, 141 are outside the template shard, including 108 built-in, 24 staging,
five harness, three language and one Annex B case.
Every official shard record matches its full-run record for the corresponding profile.
The [case ledger](template-literals-test262-cases.tsv) enumerates all historical selection,
official and diagnostic changes with exact strict IDs and adapter replies.
The 31 template passes are parse negatives with the expected parse-phase SyntaxError.
The other 58 stop at the pinned `sta.js` assignment to the inherited frozen `toString`
after running `assert.js`.
The same harness step accounts for all official Promise combinator shard harness errors.
The 38 new Promise harness errors are cases whose bodies now compile.

### Own-method diagnostic

The diagnostic evaluates the pinned harness with the existing `--diagnose-own-method`
adaptation to `sta.js` and keeps the case IDs, bodies and remaining harness sources intact.
It reports separate `diagnosticCases` and carries no official release totals.

| Diagnostic scope | Profile | Attempted | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Template shard | 29 | 89 | 0 | 0 | 0 | 89 |
| Template shard | 30 | 89 | 88 | 0 | 1 | 0 |
| Promise combinator shard | 29 | 198 | 74 | 42 | 12 | 70 |
| Promise combinator shard | 30 | 198 | 135 | 42 | 12 | 9 |

The template diagnostic leaves only
`test/language/expressions/tagged-template/template-object.js#strict` blocked.
It reaches `propertyHelper.js`, which throws ReferenceError when it accesses the disabled
global `Function` binding during setup.
All 57 template execution cases that reach their bodies pass under this diagnostic.
The Promise diagnostic adds 61 passes, including all 23 shard cases with
`promiseHelper.js`.
The other 38 are the cases that now compile and reach the official `sta.js` error.
Across the full official reports, all 55 strict cases with the `promiseHelper.js` include
continue to stop in `sta.js` before the helper runs.
The diagnostic's 42 body failures, 12 harness failures and nine unimplemented cases
retain their exact case records.

### Native phase and helper controls

The unchanged `assert.js` and `promiseHelper.js` ran together in the ordinary native
strict assertion harness on the frozen executable.
The body called `checkSettledPromises` on one fulfilled entry and one rejected entry,
with a nonempty message and distinct value and reason.
Profile 29 reported unimplemented and profile 30 returned normally with both scripts
evaluated.
Adding original `sta.js` between those includes reproduced its script 1 TypeError in
both profiles.

| Source | Request phase | Profile 29 | Profile 30 |
| --- | --- | --- | --- |
| `` `\xZ`; `` | Parse only | Unimplemented | Parse SyntaxError |
| `` obj?.tag`x`; `` | Parse only | Unimplemented | Parse SyntaxError |
| `` `x` = 0; `` | Parse only | Unimplemented | Parse SyntaxError |
| `` (0)`p${0}`; `` | Parse only | Unimplemented | Normal parse reply |
| `` (0)`p${0}`; `` | Execute | Unimplemented | Runtime TypeError |

All five phase controls used strict source and evaluated zero harness scripts.
The helper control used the following strict body after the original assertion and helper
scripts, with those files loaded in that order.

```js
const entries = [
  { status: 'fulfilled', value: 17 },
  { status: 'rejected', reason: 'reason' },
];
checkSettledPromises(
  entries,
  [{ status: 'fulfilled', value: 17 }, { status: 'rejected', reason: 'reason' }],
  'native control',
);
```

[prior-29]: script-promise-combinators.md#frozen-native-results

### Native Rust, persistence and cross-target results

At commit `9f35bebe9`, the native all-features Rust suite completed with 668 passed,
zero failed and 15 ignored, including the fresh-process SQLite acceptance fixtures.
The Cargo log SHA-256 is `de3243f9d8a8120e0a01ed764b09fcd5a7e6ee227872207e278f39b8f969acf5`.
The additional native cold Map control at `f66d57f0d` looked up one distinct object
key and value at 1,024 and 1,000,000 entries.
Both runs used 68 guest credits, 134 logical read attempts and one Map entry.
SQLite returned 116 records and 7,356 payload bytes in 3,838 VM steps with zero full scans.
These counters describe the observed row work. SQLite page visits require independent
instrumentation.

After native qualification, Chrome 158 and native SQLite exchanged the template
checkpoint in both directions. Settlement consumed 177 credits, the 176-credit attempt
rolled back, and later verification consumed 146 credits with zero compilations on
reopen. Both directions produced the same ordered output. The retained consumer reply
consumed 1,269 credits in each direction and published one output containing byte 50.

### Replay

Use the repository dependencies and pinned corpus described in the
[conformance setup](../../conformance/README.md#run-the-inventory-and-development-shard).
From the repository root at the frozen commit, run both profiles on one release executable.

```sh
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --offline --locked
run=$(mktemp -d /tmp/pigiron-template30.XXXXXXXX)
runner=rust/pigiron/conformance/test262.mjs
cp "${CARGO_TARGET_DIR:-target}/release/pigiron-test262" "$run/pigiron-test262"
chmod a-w "$run/pigiron-test262"

report() {
  output=$1
  shift
  status=0
  node "$runner" --corpus "$corpus" --engine "$run/pigiron-test262" \
    --report "$run/$output.json" "$@" || status=$?
  test "$status" -eq 1
}

for profile in 29 30; do
  report "full-$profile" --script-profile "$profile" || exit 1
  for shard in template-literals-development promise-combinators-development; do
    report "$shard-$profile" --script-profile "$profile" --shard "$shard" || exit 1
    report "$shard-$profile-diagnostic" --script-profile "$profile" \
      --shard "$shard" --diagnose-own-method || exit 1
  done
done
```

The ledger compares aligned records by path and variant and emits changed rows only.
For `prior29-selection`, compare prior full profile 29 to frozen full profile 29.
For `official-full`, compare the two full reports' `cases`.
For each diagnostic group, compare the two shard reports' `diagnosticCases`.
The reply columns use compact JSON with sorted object keys and `null` for absent replies.
The selector SHA-256 covers the runner and profile files concatenated in that order.

| Artifact | SHA-256 |
| --- | --- |
| Combined selector | `78c7fb716a8fb67065282f7a7b0e0acada26ba77550ef6fe2c0f272f76842136` |
| Native release executable | `e9cbf25a33aa21f996ae3aef3f29d45d01574861db36447e2d87b3b78276f08b` |
| Runner | `5b42f7bd8992a6e45ad20629d9127b9fb05eac2ff39746fd08a15d46b20a353d` |
| Selector profile | `af5e48213e720ce815d0a24a532e2ee4a6a5a084b3e5a427e61085d2a91deaa0` |
| `controls.json` | `1476cefc1663d8e6487ce7d52eb7f925d6cc3de3f912d8769a660a5223e222ce` |
| `full-29.json` | `02db8e1509f85fda0177d14b1bf4632b232f94a89ee78c67d39853e200e1e4c3` |
| `full-30.json` | `7f2e8a037600bfbce2b9dd8c8bcab4638dcebb0dc617de35a4695279aedb9759` |
| `native-crosscheck.json` | `02f0b254da9d8d1cafabecea593272c5cd2e0647e0104c0fef5344f8bccecd5a` |
| `promise-combinators-development-29-diagnostic.json` | `2dbbbc52c0efc6ba99bfcd0ac5c32d2fe2d5a13a69d9ab015d8d7911202e0525` |
| `promise-combinators-development-29.json` | `1f7eb00d8b91d85986e7c0e0e21ae68f472a13e378881af8343eb9aabe68f362` |
| `promise-combinators-development-30-diagnostic.json` | `c263465a5d94054ce5d2a58e7f9cb27223995e349e330da7376d506593ecd5d9` |
| `promise-combinators-development-30.json` | `fa1db4979ff8f4723712cd531b9754f7f15849b8b6f13381778d17a36782fd96` |
| `template-literals-development-29-diagnostic.json` | `46fabdebd0c796fe17891d0a46e2d7cc592452668a2aed3c3737277128e136c2` |
| `template-literals-development-29.json` | `381bc55e24dbdf1504488cbe3a0cbf42eab2ac7454bfa65e11cce44473ef43fb` |
| `template-literals-development-30-diagnostic.json` | `4849b09dfda6c698610484d6a05b5c10df87a233b62642344e2e3676c3480dd0` |
| `template-literals-development-30.json` | `476c6d8bf6876031b3a2c0e5a51a7ef65119755e411f3892273166433345410c` |
| Prior full profile 29 report | `40a45b5e2d7a2eb6109f7731258ff29b21c94d592731b6e97889bbac0d6d2e6d` |
| Case ledger | `1948c6c8ec959d57da8990ded7eb504bb8eb51f059c0e5f557e0ba03524b2e01` |
