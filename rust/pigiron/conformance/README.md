# PigIron Test262

The [Test262 contract](../spec/nodes/test262.md) defines the strict ECMAScript 2025 Script
denominator under the [locked Realm profile](../spec/decisions/realm-capabilities.md).
The runner uses the official, pinned tests and harness sources from
[TC39 Test262](https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735).

Run the native Rust binary first for guest behavior, fuel, and the selected Test262
corpus. Use native SQLite tests for persistence and restart. Follow those checks with
focused Wasm tests for browser host imports, IndexedDB and cross-target transfers.

## Native profile 68 full run

On December 4, 2026, the original-harness run at `97c2309f4` attempted all 38,207
selected variants in the pinned Test262 corpus (38,181 strict and 26 raw).
The other 64,944 variants were excluded and 568 remained unclassified.
The exclusion ledger is still under review.

| Test262 directory | Attempted | Passed | Harness error | Unimplemented | Failed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Language | 19,764 | 3,390 | 15,996 | 376 | 2 |
| Built-ins | 17,057 | 150 | 16,666 | 233 | 8 |
| Staging | 1,048 | 0 | 1,044 | 4 | 0 |
| Annex B | 223 | 7 | 196 | 7 | 13 |
| Harness self-tests | 115 | 0 | 115 | 0 | 0 |
| **Total** | **38,207** | **3,547** | **34,017** | **620** | **23** |

There were zero timeouts.
Of the passes, 3,543 were expected parse errors and four were raw tests that completed normally.
Of the harness errors, 33,961 stopped in `sta.js` on the inherited frozen `toString`
assignment, 54 hit the source limit and two hit the artifact limit.
All 23 failures were unexpected parse-time SyntaxErrors.
They cover 13 Annex B RegExp cases, eight Unicode RegExp property alias cases and two
Unicode 17 identifier cases. Their existing per-case exclusions name profiles 62 and 63.
Profile 68 selected and attempted all 23.

Reproduce with the pinned corpus and the native release adapter.
The run used the default one million fuel credits per script and a 30-second per-case timeout.

```sh
cargo build --release --locked -p pigiron --bin pigiron-test262 --features conformance-cli
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" --script-profile 68 \
  --engine target/release/pigiron-test262 --timeout 30000 --report /tmp/pigiron-profile68-full.json
```

The recorded Darwin arm64 adapter SHA-256 was
`cd533e79980a3d4a67c4e9b89a328b6b12af490fd3a31da24db5871bf335acf9`.
The selector SHA-256 was `63ef113242f9c8e198c013fc2e7528fded46ff58f5d166ff7ba9d9a9fd6fbac5`.
The complete report SHA-256 was `66bf3c15d6434b88ba323a1f6295c7e7272b362ae02cf30059256ab304c2b7ad`.

## Full-selection own-method diagnostic

Use `--diagnose-own-method-all` with a native adapter and the pinned corpus to
measure what happens after the `sta.js` initialization blocker.
The runner uses the same selection as the corresponding original-harness run
and replaces the assignment in the in-memory `sta.js` source with
`Object.defineProperty` on `Test262Error.prototype`.
The own property keeps the assignment's writable, enumerable and configurable
attributes, and the inherited frozen `Object.prototype.toString` stays in place.
Raw cases and parse negatives retain their usual harness-free execution.
See the [diagnostic registry](../spec/registries/full-selection-own-method-test262.md).

```sh
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" --script-profile 68 \
  --engine target/release/pigiron-test262 --timeout 30000 --diagnose-own-method-all \
  --report /tmp/pigiron-profile68-own-method-all.json
```

The report identifies `diagnosticScope: "all-selected"` and records outcomes
under `executionScope` and `diagnosticCases`.
The report has `targetConformant: false` and omits the original-harness
`release` totals and `cases` array.
The diagnostic exits with status 0 when every attempt passes, status 1 when
any attempt has another outcome, and status 2 for invocation or corpus errors.
Use `--diagnose-own-method` with a named shard or single case.
The full-selection option is a standalone execution mode and rejects
`--inventory`, `--shard`, `--case` and `--diagnose-own-method`.

### Native profile 68 diagnostic results

On December 6, 2026 the diagnostic used the same pinned source tree, Darwin arm64
adapter, profile, fuel and timeout as the December 4 original run.
All 38,207 selected paths and variants matched in order.
The original 3,547 passes, 620 unimplemented cases and 23 failures retained their
outcomes.
Of the 34,017 original harness errors, 21,419 passed, 5,877 failed, 49 reported
unimplemented behavior and 6,672 still had harness errors.
Neither run timed out.

| Directory | Attempted | Passed | Harness error | Unimplemented | Failed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Language | 19,764 | 17,157 | 1,840 | 376 | 391 |
| Built-ins | 17,057 | 7,302 | 4,645 | 282 | 4,828 |
| Staging | 1,048 | 426 | 85 | 4 | 533 |
| Annex B | 223 | 15 | 64 | 7 | 137 |
| Harness self-tests | 115 | 66 | 38 | 0 | 11 |
| **Diagnostic total** | **38,207** | **24,966** | **6,672** | **669** | **5,900** |

The diagnostic passes include 21,412 positive cases, 3,543 expected parse errors
and 11 expected runtime errors.
The original-harness counts above remain the release evidence.

Resolve the reported failing harness index against the prescribed include order
to locate the first failing helper.
Of the remaining harness errors, 4,127 reported a ReferenceError while loading
`propertyHelper.js` and 1,749 while loading `testTypedArray.js`.
The first helper reads the absent `Function` global to capture primordial methods.
The [locked realm decision](../spec/decisions/realm-capabilities.md) omits this global.
The second helper names several unavailable typed array constructors, starting with
`Float64Array`.
Direct profile 68 probes reproduced both missing bindings.
These counts describe blocked cases and do not predict how many would pass.
Of the failures, 4,828 are in built-ins, including 874 under Array and 866 under String.

Compare the two completed reports with the [comparison tool](compare-own-method.mjs).
It checks the corpus and execution metadata, the ordered selection, outcome totals
and the separation of release and diagnostic results.

```sh
node rust/pigiron/conformance/compare-own-method.mjs \
  /tmp/pigiron-profile68-full.json /tmp/pigiron-profile68-own-method-all.json
```

The diagnostic selector SHA-256 was
`af6b6a515f12261d29464a6609daa4e07c52df56c20e2ff1c557684d01c8a71d`.
The diagnostic report SHA-256 was
`ffee71ac81d9f9ea5cb2a39f496961e63056379d671c9d4fd86b51b1959f16c0`.

## Historical native runs

Native profile 43 and its retained profile 42 replay have a
[RegExp result ledger](../spec/registries/regexp-test262.md#native-profile-43-development-results).
The [native profile 44 ledger](../spec/registries/regexp-test262-lookahead-v2.md#native-profile-44-results)
covers lookahead, numeric references and exact replays of profiles 42 and 43.

The native Test262 adapter gives each harness script and test body one million fuel credits
by default.
For a supplementary run of a long case, pass `--engine-arg=--fuel=32000000` and an
appropriate `--timeout` in milliseconds.
The JSON report records both the adapter arguments and wall-clock limit.
Compare results under the same budget when qualifying a profile.

## Run the inventory and development shard

Use the repository's Node and Yarn dependencies.
Download the pinned archive from the repository root and preserve the archive's line endings.

```sh
revision=380d42b73e4b386bdd4364655ca130b03c3ba735
curl --fail --location "https://codeload.github.com/tc39/test262/tar.gz/$revision" -o "/tmp/test262-$revision.tar.gz"
tar -xzf "/tmp/test262-$revision.tar.gz" -C /tmp
corpus="/tmp/test262-$revision"
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" --inventory \
  --report /tmp/pigiron-test262-inventory.json
cargo build -p pigiron --bin pigiron-test262 --features conformance-cli --locked
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine target/debug/pigiron-test262 --shard language-development \
  --report /tmp/pigiron-test262-native.json
```

Use `--shard weak-collections-development --script-profile 67` for native WeakMap
and WeakSet, with profile 66 as the predecessor control.
The [case ledger and comparison](../spec/registries/weak-collections-qualification.md)
record all 185 strict cases under the original and diagnostic harnesses.
Use `--shard finalization-registry-development --script-profile 67` for the
[44 applicable strict FinalizationRegistry originals](../spec/registries/finalization-registry-qualification.md).
They are in the release inventory, and all 44 stop in the original harness on the
profile 67 predecessor.

Run the same shard with `--script-profile 68` for the native active-cell profile or
with `--script-profile 69` for the opt-in native cleanup development profile.
Build the profile 69 adapter and run the original shard with these commands.

```sh
cargo build -p pigiron --bin pigiron-test262 --features conformance-cli,native-finalization --locked
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine target/debug/pigiron-test262 --shard finalization-registry-development \
  --script-profile 69 --report /tmp/pigiron-profile69-shard.json
```

Profile 69 reports are development results.
The shard uses the upstream harness and executes ordinary Script deliveries.

Omit `--shard` to attempt all selected variants for the target.
Use `--case 'test/language/expressions/delete/identifier-strict.js#strict'` to reproduce
one case.
Use `--shard strict-function-name-development --script-profile 16` to reproduce the
[strict function binding-name parse negatives](../spec/registries/strict-parse-slice.md#strict-function-binding-names).
Use `--shard strict-assignment-target-development --script-profile 51` to reproduce the
[strict assignment-target parse negatives](#strict-assignment-target-early-errors).
Use `--shard named-async-function-development --script-profile 52` to reproduce the
[named async expression results](#named-async-function-expressions).
Use `--shard array-reduction-development --script-profile 53` to reproduce the
[514 original reduce and reduceRight cases](../spec/registries/array-reduction-test262.md).
Use `--shard regexp-unicode-properties-development --script-profile 54` to run the
[585 Unicode property escape cases](../spec/registries/regexp-properties-test262.md).
The original native harness passes all 142 parse negatives.
The 443 positives yield 435 harness errors and eight failures.
With the same executable, profile 53 passes 12 parse negatives and reports 573
unimplemented variants.
Use `--shard string-from-code-point-development --script-profile 55` for the
[12 strict String.fromCodePoint cases](../spec/registries/string-from-code-point-test262.md).
All 12 encounter the original lockdown harness error.
The separate own-method diagnostic passes eight.
The full native original-harness profile 55 run matches all 103,719 case records
of the profile 54 run, including its 38,163 attempted variants.
Use `--shard array-string-development --script-profile 56` for the
[47 strict Array and TypedArray string method cases](../spec/registries/array-string-test262.md).
All 47 stop in the original harness. Six pass the separate own-method diagnostic.
Use `--shard bigint-boxing-development --script-profile 57` for the
[104 strict BigInt object and function cases](../spec/registries/bigint-boxing-test262.md#native-profile-57-results).
The original harness stops all 104.
The separate own-method diagnostic records 68 passes, two body failures, 18 harness errors,
and 16 unimplemented cases.
The full profile 57 original-harness run matches all 103,719 case records of profile 56,
including 38,163 attempts.
The ledger separates the remaining locked-realm and operator dependencies from the
directed BigInt conversion controls.
Use `--shard bigint-comparison-development --script-profile 57` for the
[61 strict BigInt comparison baseline cases](../spec/registries/bigint-comparison-test262.md).
The original harness stops all 61.
The separate own-method diagnostic records 22 passes and 39 unimplemented cases.
Run the same shard with `--script-profile 58` for the
[native comparison results](../spec/registries/bigint-comparison-test262.md#native-profile-58-results).
Under profile 58 the original harness still stops all 61, and all 61 pass the
separate own-method diagnostic.
The boxing diagnostic gains three passes, including the mixed comparison in the
radix-letter loop.
The full profile 58 original-harness run matches all 103,719 profile 57 case records.
Use `--shard bigint-operators-development --script-profile 59` for the
[108 strict BigInt operator, compound reference, and Math.pow cases](../spec/registries/bigint-operators-test262.md).
The original harness stops all 108.
The separate own-method diagnostic records 105 passes and three unchanged
`propertyHelper.js` initialization errors.
The boxing diagnostic gains 13 passes and retains its 18 harness errors and two body failures.
The full profile 59 original-harness run matches all 103,719 profile 58 case records.
Use `--shard object-descriptor-family-development --script-profile 60` for the
[2,401 strict Object descriptor cases](../spec/registries/object-descriptor-family-baseline.md#native-descriptor-family-replay).
The original harness stops all 2,401.
The separate own-method diagnostic records 1,312 passes, 382 body failures,
and 707 harness errors.
The full profile 60 original-harness run matches all 103,719 profile 59 case records.
Use `--shard json-development --script-profile 61` for the
[143 selected original strict JSON cases](../spec/registries/json-guest-qualification.md).
Use the same shard with `--script-profile 60` for the predecessor comparison.
Run each profile with its original harness first, then use
`--diagnose-own-method` for the separate harness diagnostic.
For the full comparison, run the optimized native adapter without `--shard` or
`--diagnose-own-method`.
Use `--shard map-development` to attempt the selected upstream Map and Map iterator cases.
Use `--shard binding-pattern-development` for declarations, synchronous for-of heads, catch
bindings, and formal parameters.
Use `--shard string-iterator-development --script-profile 9` for the String iterator
factory, prototype, and synchronous for-of cases, including the assignment-head control.
Use `--shard bound-functions-development --script-profile 13` for the selected strict
Function.prototype.bind cases.
Use `--shard reflection-keys-development --script-profile 12` for the two Object
methods and the selected ordinary property descriptor case.
Use `--shard for-in-development --script-profile 11` for synchronous `for-in`.
Use `--shard guest-symbols-development --script-profile 19` for Symbol builtins,
primitive and wrapper behavior, dynamic keys and names, and collection interactions.
Use `--shard coalescing-development --script-profile 20` for nullish coalescing
expressions and their parse-negative cases.
Use `--shard exponentiation-development --script-profile 21` for Number exponentiation,
compound-assignment and computed-name companions, and `Math.pow`.
Use `--shard bitwise-development --script-profile 22` for Number bitwise and shift
operators, their compound assignments, and the coalescing and computed-name companions.
Use `--shard boxed-scalars-development` for the [boxed scalar native shard](../spec/registries/boxed-scalars-test262.md).
The same options select the profile and shard on native and Chrome.
A test run exits with status 1 if any attempted case fails or a full run falls short of the
target's conformance gate.
Invocation and corpus verification errors exit with status 2.
A report written with `--report` has a short terminal summary.
Without `--report`, the complete JSON report goes to stdout.

## Selection and results

The selector validates the corpus tree digest over the exact bytes of every test and harness
file, `features.txt`, and `INTERPRETING.md`.
It records a row per file and execution variant, including fixtures and excluded variants.
Default cases have a selected strict and an excluded sloppy variant unless another profile
rule applies to the strict variant.
A raw case uses its original source and excludes the automatic harness.
Known proposal and edition exclusions use Test262's pinned feature catalog and the published
[ECMAScript 2025](https://tc39.es/ecma262/2025/) and
[ECMAScript 2026](https://tc39.es/ecma262/2026/) editions.
The pinned feature catalog also lists post-2025 features under its standard-feature section.
The profile names those tags explicitly.
Each excluded variant records its first applicable rule.
The per-case exclusions include a reason describing the relevant difference from the profile.
The same rules apply to the development shard and full inventory.

Unknown metadata and source that needs a decision about the applicable host capabilities or
runtime string compilation remain `unclassified` for review.
Source checks are conservative triage and can also match comments or unrelated identifiers.
The exclusion ledger is pending review.
An implementation failure leaves an in-scope case in the denominator.

The report identifies the pinned corpus, selector digest, language, lockdown profile,
target, host, engine build, adapter, and timeout.
It includes totals by outcome, feature, variant, and disposition reason, plus every case and
its result.
Feature counts can overlap because each case can have several tags.
`executionScope` tallies the requested shard or individual case.
`release` counts every variant including cases left `unexecuted`.
Release conformance requires complete native and browser runs against the same reviewed
denominator.
The browser target uses a separate engine build and records the browser user agent in each
completed adapter reply.

## Run the shard in Chrome

Build the same Rust Test262 executable for `wasm32-wasip1` and point `chrome` at an installed
Google Chrome or Chromium executable.

```sh
rustup target add wasm32-wasip1
cargo build -p pigiron --bin pigiron-test262 --features conformance-cli --locked \
  --target wasm32-wasip1
wasm=target/wasm32-wasip1/debug/pigiron-test262.wasm
wasm_sha=$(shasum -a 256 "$wasm" | cut -d' ' -f1)
chrome='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine rust/pigiron/conformance/browser-adapter.mjs --engine-arg "$chrome" \
  --engine-arg "$wasm" --target browser --engine-build "$wasm_sha" \
  --shard language-development --timeout 20000 --report /tmp/pigiron-test262-browser.json
```

The adapter launches Chrome with a temporary profile and instantiates a fresh copy of the
PigIron Wasm module per case.
Its WASI imports carry the CLI request and response bytes, supply an empty environment,
and report process exit.
Test source and harness are passed as data to the PigIron executable.
A browser transport error or Wasm trap is a harness failure.

The following probe uses the same Chrome and Wasm build.
The first harness script schedules a Promise reaction.
The second harness script checks the reaction's result and updates it again.
The test script checks the final value.
The expected reply has `status: "normal"` and `harnessEvaluated: 2`.

```sh
node rust/pigiron/conformance/browser-adapter.mjs "$chrome" "$wasm" <<'JSON'
{"harness":["let observed = 0; new Promise(function (resolve) { resolve(7); }).then(function (value) { observed = value; });","if (observed !== 7) { throw new RangeError('reaction did not run'); } observed = observed + 1;"],"source":"if (observed !== 8) { throw new RangeError('harness did not run'); }"}
JSON
```

## Adapter protocol

The runner starts a fresh adapter process for every attempted case.
The adapter creates a fresh PigIron Realm and uses that target's compiler, verifier, and
runtime with Script execution profile 8 (binding patterns) by default.
Use `--script-profile 9` for String iterators, `10` for Promise methods, or `11` for
synchronous `for-in`.
Use `--script-profile 19` for guest Symbols, `20` for nullish coalescing, `21` for
Number exponentiation, or `22` for Number bitwise operators.
Each script is compiled and granted under that profile.
The runtime drains Promise jobs from each script before the adapter observes its completion
or evaluates the next script.
For strict variants the runner prefixes the upstream directive and preserves all original line
endings.
For raw variants it sends the exact source contents.
For executable non-raw tests it passes the unchanged Test262 harness scripts in order,
starting with `assert.js` and `sta.js`, then `doneprintHandle.js` for async cases, and
then the test's includes.
Parse negatives send only test source because they must stop before evaluation.

The request is one JSON object on stdin with `harness` (array of source strings),
`source`, `async`, `raw`, and optional `negativePhase` (`parse` or `runtime`) and numeric
`scriptProfile`.
The native adapter accepts profiles 8 through 63.
The browser runner checks its own profile list. Profile 62 is available on both targets,
and profile 63 requires the native adapter.
The adapter evaluates the harness scripts in the same fresh global environment as the test
and reports the count of evaluated harness scripts as `harnessEvaluated`.
It returns one JSON object on stdout with `status` (`normal`, `throw`,
`unimplemented`, or `harness-error`).
A throw reports `phase` (`parse` or `runtime`) and `type`, the exact name of the
identified intrinsic exception constructor.
A runtime throw carries `type: null` if the adapter cannot identify an intrinsic
constructor, including for primitive throws or ordinary objects with error-like properties.
A normal async completion requires `asyncComplete: true` based on the official success
string from `print` after job-queue drain, with no failure signal.
The adapter installs a print function from a private compartment for async cases.
After the test and its jobs run, the host checks for exactly one success and no failure.
A completion signal from harness setup is a harness error.
A quiescent run without that string fails.
An unsupported compiler feature, invalid reply, or missing harness execution cannot
satisfy an expected throw.

The locked profile retains the frozen data property for `Object.prototype.toString`.
The upstream `sta.js` assignment to `Test262Error.prototype.toString` therefore
throws during harness initialization. Count every affected selected variant as a
harness error and preserve the original harness and test sources.
See the [lockdown decision](../spec/decisions/prototype-overrides.md).

## Native and browser development results

The pinned inventory contains 54,137 files and 103,719 variants or fixtures.
The selection admits 38,364 variants, excludes 64,733, and leaves
622 awaiting review. Of the open cases, 620 concern runtime compilation and two mix
cross-global setup with species semantics.

| Run | Attempted | Passed | Unimplemented | Harness error |
| --- | ---: | ---: | ---: | ---: |
| Profile 10 native, full selection | 38,364 | 162 | 21,122 | 17,080 |
| Profile 10 native and Chrome, each, `promise-methods-development` | 43 | 0 | 8 | 35 |
| Profile 9 native, full selection | 38,364 | 89 | 21,195 | 17,080 |
| Profile 9 native and Chrome, each, `string-iterator-development` | 17 | 0 | 1 | 16 |
| Profile 8 native, full selection | 38,364 | 89 | 21,195 | 17,080 |
| Profile 8 native and Chrome, each, `binding-pattern-development` | 19 | 2 | 6 | 11 |
| Profile 7 native, full selection | 38,364 | 88 | 22,458 | 15,818 |
| Profile 7 native and Chrome, each, `map-development` | 17 | 0 | 0 | 17 |
| Profile 6 native with synchronous for-of, full selection | 38,364 | 88 | 22,458 | 15,818 |
| Profile 6 native and Chrome, each, `language-development` | 18 | 2 | 3 | 13 |
| Earlier profile 5 native and Chrome, each, `arrow-development` | 8 | 4 | 0 | 4 |

The profile 10 native run matched every case row of the combined profile 9 run.
All 162 passes were parse-negative cases.
The focused Promise run selected all 14 catch and 29 finally cases from the pinned corpus.
Both adapters reported the same outcomes and replies after removing the browser
user-agent field. The 35 harness errors occurred in upstream `sta.js` before the
test bodies, and eight cases required unimplemented language features.
Separate PigIron integration tests exercise the methods with the locked intrinsics.

The profile 10 development builds were based on `274a7e956`.
The selector digest recorded by the runner was
`bd2afd410af80e93bf92aaaced0835ee08856f613250d4f48081fa5500e6977d`.
The binary SHA-256 digests were
`d61324264c0929ac412e45707e4b555eeb9c0157b765144713d714e2d26c0c0d` for native
and `6fcfacfe11740c63b50d2b053840d90a2f1ed5acf7106ae74d7b8aeeb4318767` for Wasm.
The reports under `/private/tmp/pigiron-profile10-official` identify the exact inputs.

| Profile 10 report | SHA-256 |
| --- | --- |
| `full-native.json` | `2b069d80f09601e6891a0064557c464936ebbfeb8f3e0c9c2770c721befaa2a7` |
| `shard-native.json` | `fce5ae95592360774ba67e1565adcf38d4ae23f4d7bce3653a4d064cf3e0e1c8` |
| `shard-chrome.json` | `c4b11d9c7b516110c0f058b698f8692df2dc372fee03aa6dbca54b04a2afeed8` |

The profile 9 release binaries were built from a frozen working-tree snapshot based on
`6e7796eeb3f4768ecadf9a26142fbf12f3c44209` at
`/private/tmp/pigiron-profile9-source.Vmm44x`.
The snapshot includes the v9 engine and intrinsic manifest changes and predates the separate
binding-pattern syntax diagnostics.
The native executable SHA-256 was
`4803b80a8a5280b43129149d112358c2f08a43f80e3acd03b744350150dd19a4`.
The `wasm32-wasip1` executable SHA-256 was
`898f196b0e814b6c48cd1924cc58daa7f1e1afeebc6491a3b68a1e4e342e567a`.
The selector SHA-256 was
`8a026ab54f9d5c82173afad610ab1a74d3bd0b1183ee3af3d610ae6e9156def3`.
The unchanged browser adapter SHA-256 was
`1257b719e09a6434a689f31e880115a12f1a9652a63b1b6ccf184e7a159ba316`.
The browser ran Google Chrome 158.0.8127.37 in headless mode.

The profile 9 run reports are in `/private/tmp`.
Each run exited with status 1 and left the conformance gate unsatisfied.

| Report | SHA-256 |
| --- | --- |
| `pigiron-profile9-full-native.json` | `0ddcb1ea965b6158f418d583774f2355509628c5e8031c6ba3fba07badf9c175` |
| `pigiron-profile9-string-native.json` | `8891c05985ab12eb322d9420d2222203b9ca2363dd5b12fab82a04d31f8858ab` |
| `pigiron-profile9-string-chrome.json` | `dea36d9930b95abbf7cf102bf660e5c5af7143b7e0501d93de57865f4807b013` |

The full profile 9 native report matches every profile 8 case row, including path, variant,
selection metadata, disposition, outcome, and reply.
The official denominator remains 38,364 selected variants.

The profile 9 shard reports have identical case rows after removing the browser user agent.
The String iterator shard attempts all six factory tests, all seven prototype tests,
three direct for-of tests, and the assignment-head staging control
`test/language/statements/for-of/dstr/array-elision-val-string.js#strict`.
The staging control stops at unsupported assignment-head syntax before harness setup.
For each of the other 16 cases the original upstream `assert.js` runs successfully
and the original `sta.js` throws TypeError while assigning an inherited frozen
`toString`.
Six of those test bodies also expect mutable or configurable built-in descriptors for
the factory property, the factory and next methods' `length` and `name`, or the
prototype's `Symbol.toStringTag`.
Those expectations conflict with the locked profile.
The upstream harness stops before those checks.
Independent locked reflection and local behavior checks live in the PigIron String
iterator test suites.

### Profile 30 native template literals

Profiles 29 and 30 were qualified with one frozen native executable and selector.
The 89-case official template shard moved from 89 unimplemented cases to 31
parse-negative passes and 58 errors in the pinned `sta.js`.
The 198-case official Promise combinator shard moved from 151 `sta.js` errors and
47 unimplemented cases to 189 `sta.js` errors and nine unimplemented cases.
The official conformance gate remains unsatisfied.

The separate own-method diagnostic records 88 passing template cases and one
`propertyHelper.js` failure at the disabled global `Function` binding.
It records 61 additional Promise combinator passes, including 23 with the unmodified
`promiseHelper.js`.
The [native qualification ledger](../spec/registries/template-literals-test262.md#frozen-native-results)
records the full comparison, helper controls, artifact digests and replay commands.

### Profile 29 native Promise combinators

On one frozen native executable and selector, profiles 28 and 29 matched all 103,719
inventory records, including the 38,163 attempted cases.
Each profile passed 558 cases, reported 20,974 harness errors and left 16,631
unimplemented.
All 198 `promise-combinators-development` shard records match their full-run records.
The shard reports 151 errors in the original `sta.js` and 47 unimplemented cases.
The official conformance gate remains unsatisfied.

The separate `--diagnose-own-method` mode defines the pinned
`Test262Error.prototype.toString` as an own property during `sta.js` setup.
It keeps the test bodies, other harness scripts, selection and case modes unchanged.
Its `diagnosticCases` records contain 4 passes for profile 28 and 74 for profile 29,
with 71 newly passing bodies.
The [qualification ledger](../spec/registries/script-promise-combinators.md#frozen-native-results)
records the exact case transitions, remaining blockers and digests.

From the repository root with the pinned corpus from the setup above and repository Node
dependencies available, build once and run both profiles.
The runner exits with status 1 for incomplete runs.

```sh
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked
run=$(mktemp -d /tmp/pigiron-promise29.XXXXXXXX)
runner=rust/pigiron/conformance/test262.mjs
cp "${CARGO_TARGET_DIR:-target}/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
for profile in 28 29; do
  node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile "$profile" \
    --report "$run/full-$profile.json"
  node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile "$profile" \
    --shard promise-combinators-development --report "$run/shard-$profile.json"
  node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile "$profile" \
    --shard promise-combinators-development --diagnose-own-method \
    --report "$run/diagnostic-$profile.json"
done
```

### Profile 28 native synchronous generators

On a single frozen native binary and selector, profiles 27 and 28 each ran
38,163 selected cases.
Profile 28 passed 558 cases, reported 20,974 upstream harness errors and left
16,631 cases unimplemented.
The increase of 178 passes consists entirely of parse negatives.
Another 1,283 cases moved from unimplemented to the existing TypeError in
upstream `sta.js`.
The 695-case generator shard reports 94 passes, 589 harness errors and 12
unimplemented cases, with all records matching the full run.
Profile 27 on the candidate matches the frozen predecessor on all 103,719
inventory records.
The final native replay after the consumer transfer view fix reproduced the
earlier rows and recorded zero timeouts at 5,000 ms per case.

A separate diagnostic using the intact test bodies and a reduced harness
completed 548 body checks and passed the same 94 parse negatives.
The [generator qualification ledger](../spec/registries/generator-test262.md#frozen-native-profile-28)
records the exact dispositions, report digests and replay command.

### Profile 27 native AggregateError

The frozen native runs for profiles 26 and 27 and the earlier corrected profile 26
report match on all 103,719 case records.
Each run attempted 38,163 variants, with 380 passes, 19,691 harness errors and 18,092
unimplemented.
All 156 native Error shard results match their full-run records, including the 23
AggregateError harness errors in unchanged `sta.js`.
The selected staging AggregateError case stops at unsupported syntax before harness
evaluation, outside the shard.

Separate diagnostics with unchanged AggregateError bodies and the prior reduced harness
show seven new normal completions.
The [qualification ledger](../spec/registries/native-errors-test262.md#profile-27-aggregateerror)
records the exact blockers, report hashes and replay command.

### Profile 26 native Errors

The current catalog reader recognizes the three section headings in the pinned
`features.txt`. Two double-hash comments inside the proposals section previously
ended it early. On the same frozen profile 26 Rust binary, correcting that reader
moved 168 selected variants to the proposal exclusion. These covered source-phase
imports, deferred imports, immutable ArrayBuffers, private fields on nonextensible
objects, await dictionary and iterator join. One already-excluded source-phase
test changed its recorded reason. All other case records matched exactly.
The corrected run attempted 38,163 variants, with 380 passes, 19,691 harness errors
and 18,092 unimplemented. It excluded 64,934 variants and left 622 unclassified.
The full report SHA-256 is
`7a658c182a960ad134547533e38a15339d255057d668d5a226690ba81b7e7b7a`.

The native Rust run attempted 38,331 selected variants on both profiles 25 and 26
using the same executable and the preceding selector recorded in the Error ledger.
Both runs passed 380 cases, reported 19,843 harness errors and left 18,108 unimplemented.
Compared with the earlier profile 25 inventory, 33 strict variants testing the later
stack accessor proposal moved into the edition exclusion.
The 156-case Error shard agrees with the full native run on every case.
The separate 36 direct guest probes check constructor behavior, abrupt completions and
exception classification.
See the [native Error qualification ledger](../spec/registries/native-errors-test262.md)
for the case-by-case comparisons, hashes and reproduction command.

### Profile 25 native Set composition

The frozen release runs for profiles 24 and 25 match on all 103,719 case records.
They also match the historical profile 24 release on each record. The full selected
suite attempted 38,364 cases, with 380 passes, 19,874 harness errors and 18,110
unimplemented. All 391 selected Set-shard cases agree with their full-run counterparts.
The official shard has 316 harness errors and 75 unimplemented cases. Each harness
error occurs at the assignment to the inherited frozen `toString` property in `sta.js`.

A separate diagnostic ran the unchanged strict bodies with the official assertion
library, declared includes and the original `Test262Error` constructor.
All 205 core and iterator cases kept their earlier replies, including 145 normal
completions. Of 186 composition cases, 73 completed normally, up from 14 on
profile 24. The remaining 113 stopped at unsupported syntax (74), the property
helper's lookup of the absent global Function (21), assertions expecting extensible
intrinsic functions (7), assignment to inherited Array.prototype.keys (7), and
assignment to frozen Set.prototype.add (4). Those results are diagnostic only.
The [native guest fixtures](../tests/set_composition.rs) cover both traversal
branches, observable callbacks, exact debit boundaries and rollback.

The native evidence directory is `/private/tmp/pigiron-composition-native.yc9pixj5`.
It contains the frozen candidate, historical comparison, unmodified release reports
and separate body probes. The [shard registry](../spec/registries/set-composition-test262.md)
provides the corpus revision and the sorted composition case-ID digest.
Use the profile 24 reproduction command below with `--script-profile 25`.

### Profile 24 native Set

The [Set shard](../spec/registries/durable-set-test262.md) retains 391 strict cases.
Every one has the same case record in the full profile 24 native run. Profiles 23 and 24
also agree on all 103,719 release rows, including exact adapter replies and dispositions.
Both runs used the same frozen Rust executable, runner, selector and corpus.
The earlier profile 23 release run has the same case records.

| Native Test262 | Attempted | Passed | Harness errors | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Full selected suite | 38,364 | 380 | 19,874 | 18,110 |
| Durable Set shard | 391 | 0 | 316 | 75 |

The official harness stopped at its inherited frozen-property assignment in all 316 harness
errors. The 75 unimplemented rows cover the BigInt core case and 74 composition cases.
The release ledger review is pending. All three official runs exited 1.

Separate diagnostics ran unchanged strict test bodies with the original `assert.js`,
prescribed helper files and the error constructor extracted from `sta.js`.
The [native guest tests](../tests/durable_set.rs) also check constructor and method semantics
directly, including callback reentrancy and a replay at every insufficient budget.

| Diagnostic group | Cases | Normal completion | Remaining stops |
| --- | ---: | ---: | --- |
| Core Set and Set Iterator | 205 | 145 | 36 helper initialization failures, 7 missing Array `shift`, 7 missing WeakSet, 6 writes to locked `Set.prototype.add`, and one each for Function, Reflect.construct, BigInt syntax and `new Error()` |
| Seven composition methods | 186 | 14 | 74 unimplemented, 63 TypeError, 21 helper initialization failures and 14 guest assertion throws |

All 145 core normal completions previously stopped under profile 23. In each of the 36
helper failures, initializing `propertyHelper.js` first reads the missing global Function.
All 14 normal composition cases expect a TypeError for a malformed argument. Calling an
absent method throws the same type before the argument can be checked. A descriptor probe
confirms all seven composition properties are absent. These diagnostics contribute zero
official passes. The cold SQLite tests additionally compare a saved Set iterator after a
typed reply with a continuously open control, including heap records, fuel and output identity.

The local native evidence directory is `/private/tmp/pigiron-durable-set-native.etpbhrr7`.
The source archive captures the integration working tree based on `29d6c4af86d9bc4e0176fcf33d22d1e4b1e1f2f8`.
The per-file manifest and read-only executable identify the inputs to the qualification.
The native build used `cargo build --release --locked --offline -p pigiron
--features conformance-cli --bin pigiron-test262`.

| Qualification input or output | SHA-256 |
| --- | --- |
| `source.tar` | `624c314b172b1c7e80551b585ed731e77892a9c5225be794566054d2e764dcd9` |
| `source.sha256` | `9601db9ca95b09d33d6c40fef06dd1fdba422dca73ce0318c201b782dabc0b56` |
| `corpus.tar.gz` | `4aa140c0bde224ee34c2239c177acbcb0cb62bc77007c1355bc46f877fea5508` |
| `test262.mjs` | `234748ac3a0b06ef715ce60061abaaa7e48f0dc42a94d0bfcffb81b30817054b` |
| `profile.json` | `683b71b534f145bea2ccbe6b58067288743dc78ad77acd81f3a835983b0a9738` |
| `native` | `c6931760931f30af84f2de4c6d96494893a1080997680351e2fed6aac1a54e85` |
| `full-native.json` | `abeecd7dc61640318758513dc6e187a5c6bbf11ab376cc2f3cebdd36d06d6fda` |
| `profile23-native.json` | `3e59da593198f7244fa67159f66b58c397fecab68ae2751749e0454fa3c6287b` |
| `shard-native.json` | `dee49ccea3fbc6533f7816b9329736d78fe05f9318220284f13ed9a8db36abc2` |
| `diagnostics.json` | `317a1731b0ab58d1d092e10c9feb0b5214781952c6a95e2ad5d58b407c2b4bf7` |
| `direct-probes.json` | `05c13a380ec72193fe783cb2d76c208c39ee0e6b3813dff2de564656ee5291b1` |
| `independent-set-triage.json` | `bba6034fb86af0c02c1c0a5f29d2e32b0b9c29dd255c5851730cdf6079ff171e` |
| `independent-set-triage.py` | `63454fb537072ba1d1d6829990b6eb5e43264211a1b33a2319acce868e82c19c` |

Reproduce the official native Set shard with the pinned corpus and the release binary.
Removing the shard option runs the full release inventory.

```sh
node rust/pigiron/conformance/test262.mjs --corpus "$TEST262" \
  --engine target/release/pigiron-test262 --script-profile 24 \
  --shard durable-set-development --report "$run/shard-native.json"
```

### Profile 23 boxed Boolean and Number

| Native run | Attempted | Passed | Unimplemented | Harness error | Exit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 380 | 18,110 | 19,874 | 1 |
| `boxed-scalars-development` | 503 | 0 | 2 | 501 | 1 |

The [boxed scalar registry](../spec/registries/boxed-scalars-test262.md) pins the shard's
case IDs and describes its derivation.
The full profile 23 report matches all 103,719 case rows in the integrated switch profile 22
report and in a fresh profile 22 run using the profile 23 runner and executable.
The comparison includes selections, metadata, outcomes and adapter replies.
Every attempted shard row also matches its corresponding full row.
The 501 shard harness errors occur after the original `assert.js` completes.
The original `sta.js` throws TypeError while assigning an inherited frozen `toString`
before any test body or prescribed include runs.
The two remaining shard cases use unsupported BigInt syntax.
The native release conformance gate remains unsatisfied.

#### Boxed scalar body diagnostics

Separate native diagnostics prepend the official strict directive to the original bodies and
provide the pinned `assert.js`, prescribed includes and exact `Test262Error` constructor.
They omit the original `sta.js` initialization and contribute zero official passes.
All 116 bitwise companions reproduced their original profile 22 ReferenceError replies
using the frozen profile 22 executable.
All 116 completed normally on profile 23.
Of the remaining bodies, 35 of 48 Boolean cases and 239 of 339 Number cases completed
normally in the diagnostic.

Of the 113 stopped diagnostics, 54 stop at `propertyHelper.js` initialization because it
reads the absent `Function` global. Many of those bodies also expect mutable descriptors.
Another 38 reach checks for deferred Number-owned methods, including
`Number.parseFloat`, `Number.parseInt`, and the prototype's formatting methods
`toExponential`, `toFixed`, `toLocaleString` and `toPrecision`.
Six attempt strict deletion or assignment of a frozen scalar prototype method.
The other diagnostics require `Date` (4), `Function` (4), `Reflect.construct` (2),
global `isFinite` (2), BigInt syntax (2), or `String.fromCharCode` (1).
The per-case ledger records the observed stop and its cause.

Guest probes exercise aliased constructors, primitive and wrapper method dispatch, signed
zero and brand checks, radix formatting, aliased predicates, and boxed Array callbacks.
The radix probe verifies every letter digit in bases 11 through 36 without
`String.fromCharCode`.
The frozen assignment probes check both the inherited write failure and successful
coercion through an explicitly defined own method.
The inherited `Object.prototype.toLocaleString` remains callable with a Number wrapper.
The Number-owned locale formatter remains deferred, along with the other deferred
Number prototype methods and the two static parsers.
Calls through aliases of absent methods reach runtime TypeError, while missing globals
reach runtime ReferenceError. BigInt syntax retains its compile-time disposition.

#### Frozen profile 23 native build

The bundle at `/private/tmp/pigiron-boxed-native-final.v0A3Pg` contains the exact Rust and conformance
inputs based on `780be47cc2dec6d791e5439c09a9a8c82920cdab`, the content manifest and
read-only native executable, pinned corpus archive, official reports, body diagnostics,
and the commands used for comparison and guest probes.
The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The consumer delivery registry and SQLite integration fixture received evidence updates after
the snapshot. The native runner and its compiled inputs match the frozen source.
The corpus revision is `380d42b73e4b386bdd4364655ca130b03c3ba735` and the corpus tree
SHA-256 is `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The selector SHA-256, computed over runner and profile bytes, is
`36c9d612daafa8729df485159e741a89932772528811462c1583e5fee2247a99`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `077ec08d06f2812035bfc0e8d5d13ab7e6f3fc18e7664a1407fd9f89afaa0ab5` |
| `source.sha256` | `1a10daa43c12d1ff9e5e9e4cd384215b5cf4141ece533a71c42a5b13ef276f63` |
| `corpus.tar.gz` | `4aa140c0bde224ee34c2239c177acbcb0cb62bc77007c1355bc46f877fea5508` |
| `native` | `b7e688bf4299805a4b3e0a872ce5e65fe61f92cef06e4ac3aed17636579f0903` |
| `full-native.json` | `e2cdc3e73afdc7d8c78c3060e6f99068ae17aeac8b01717e5e94f2dccad802a4` |
| `shard-native.json` | `d186eae2529f95f50ee15253dd2172584d6686b25fbef3ebf9f3fa55c1d759e3` |
| `profile22-native.json` | `168a0c8c340e5e25bb1879db0400847c206912f60c2b8251916973f691e5b5b8` |
| `baseline/integrated-switch-full.json` | `fae427cc5832a0874b74a3f587c01b23b3479a868fe9718626afdb1d974c2e7d` |
| `profile22-to-23.json` | `37517e5f3dc66819f61f5a7bb8ace1921282415f10551d2defa5c3eb0985b570` |
| `diagnostics.json` | `d7de0f417916b28e623fd2e6c22f82a36a6bcfd4b3c560b6e9ad26ebc7a45f6a` |
| `diagnostic-stops.json` | `2475eaaa29711b91cab6ef415f669e6b97c6bd959835bf08ff7a7e97d3277378` |
| `guest-probes.json` | `1bf1f3af7b1010768b1b598e8591aa9a0b3345972cc3cff6a75c37b70fb6880c` |

With the repository's Node dependencies available, build from the extracted source and
use the corpus from the bundle.

```sh
bundle=/private/tmp/pigiron-boxed-native-final.v0A3Pg
corpus="$bundle/test262-380d42b73e4b386bdd4364655ca130b03c3ba735"
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile23-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 23 \
  --shard boxed-scalars-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 23 \
  --report "$run/full-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 22 \
  --report "$run/profile22-native.json"
```

To replay the separate body diagnostics, comparison, and guest probes on the saved bundle,
run the following with Python 3.

```sh
python3 "$bundle/compare.py" "$bundle"
python3 "$bundle/diagnostics.py" "$bundle"
python3 "$bundle/classify.py" "$bundle"
python3 "$bundle/probes.py" "$bundle"
```

### Strict assignment-target early errors

The pinned `test/language/expressions/assignmenttargettype/` directory contains 316 parse
negatives.
Six carry the upstream `module` flag.
The shard attempts all 310 parse negatives eligible for strict Script.
This includes `direct-import.meta.js` and `parenthesized-import.meta.js`, which carry
only the `generated` flag.
Script forbids `import.meta` independently of the assignment target rule.
The eight upstream positive controls fall outside this parse-negative shard.
The selection covers direct and parenthesized assignment targets, compound assignments,
prefix and postfix updates, and synchronous `for-in` and `for-of` heads.
It also attempts cases involving syntax that the compiler may leave unsupported.

```sh
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine target/debug/pigiron-test262 --script-profile 51 \
  --shard strict-assignment-target-development --report /tmp/pigiron-assignment-target.json
```

| Native profile 51 | Passed | Unimplemented |
| --- | ---: | ---: |
| Baseline at `3acd7ba958af26d51474d7886709b520ba73e734` | 74 | 236 |
| Strict assignment-target changes | 310 | 0 |

Every variant returned a parse-phase `SyntaxError` with `harnessEvaluated: 0`.
The 236 newly passing variants include `parenthesized-identifierreference-eval-strict.js#strict`
and `direct-callexpression-as-for-of-lhs.js#strict`.

The full native profile 51 run attempted 38,163 variants with the original upstream harness.
It passed 2,939, reported 1,771 unimplemented, and recorded 33,438 harness errors and 15
failures.
Compared with the retained full native profile 49 run on the same corpus, exactly 306
variants moved from unimplemented to a parse-phase `SyntaxError` pass with
`harnessEvaluated: 0`.
The other 103,413 inventory records matched, including all existing failures and harness
errors.
All 310 assignment-target shard results matched their full-run records.

The five positive controls eligible for strict Script cover `await` as an identifier and
computed and named properties on ordinary members and call results.
Each official run stopped at the existing `TypeError` in upstream `sta.js`.
All five unchanged test bodies completed normally in separate runs with
`--diagnose-own-method` and the corresponding `--case`.

### Named async function expressions

The named async expression shard attempts 33 strict Script variants from
`test/language/expressions/async-function/` in the pinned corpus.
Profile 51 passed two and reported 31 unimplemented.
Profile 52 passed all 14 parse negatives with zero harness scripts evaluated.
The other 19 stopped in the original `sta.js` when it assigned an inherited frozen method.
The separate `--diagnose-own-method` run passed 32 of 33.
The remaining `name.js` case encountered a `ReferenceError` in `propertyHelper.js`.

The full native profile 52 run used the same pinned corpus and original harness as profile 51.
Both runs attempted the same 38,163 variants.

| Full native run | Passed | Unimplemented | Harness errors | Failed |
| --- | ---: | ---: | ---: | ---: |
| Profile 51 | 2,939 | 1,771 | 33,438 | 15 |
| Profile 52 | 2,993 | 1,687 | 33,468 | 15 |

Of the 103,719 inventory records, 84 changed.
All 84 were unimplemented under profile 51.
Profile 52 passed 54 with parse-phase `SyntaxError` and `harnessEvaluated: 0`.
The other 30 reached the original `sta.js` and stopped at its existing `TypeError`.
All 33 named async shard records matched their full-run results.

The [native guest fixtures](../tests/named_async_functions52.rs) check the explicit
name descriptor and private self binding directly.
They also compare the effects and fuel of recursion after a pending `await` across
uninterrupted execution, SQLite reopen and typed transfer.

### Strict switch early errors

The native profile 22 adapter reports a second default clause and proved case-block
declaration conflicts as parse-phase SyntaxError before harness execution.
Within `test/language/statements/switch/`, the pinned strict examples include
`S12.11_A2_T1.js`, `syntax/redeclaration/let-name-redeclaration-attempt-with-let.js`,
and `syntax/redeclaration/var-name-redeclaration-attempt-with-let.js`.
All three report `harnessEvaluated: 0`.

The full native run used the same corpus, selector, profile 22 and 38,364 attempted variants
as the bitwise baseline below.
Exactly 25 strict switch parse negatives moved from unimplemented to passed,
including one duplicate default and 24 declaration conflicts.
The new run recorded 380 passes, 18,110 unimplemented cases and 19,874 harness errors.
All other case rows matched the baseline.

The official positive control `S12.11_A1_T1.js#strict` still stops in the original
`sta.js` with TypeError after `assert.js`.
A separate body diagnostic supplies the unchanged `assert.js` and the exact
`Test262Error` constructor extracted from the pinned `sta.js`.
The original switch body completes normally in that diagnostic on both adapters.
The official positive outcome remains a harness error.

### Profile 22 Number bitwise operators

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 355 | 18,135 | 19,874 | 116.02 s | 1 |
| `bitwise-development` | 454 | 60 | 46 | 348 | 4.68 s | 1 |

The seven operator directories contain 233 files.
The shard attempts 220 strict variants from those directories.
Six files declare `noStrict`, and seven strict variants use runtime string compilation
and retain their existing applicability review.
The shard also attempts 126 legacy and 24 numbered strict compound assignments, 24 strict
target and whitespace cases, six ordinary property-key-once cases, 42 generated
assignment-target cases, nine computed-name companions, and three coalescing companions.
The numbered strict compound assignments retain five additional runtime compilation review
rows outside the attempted selection.
The 24 legacy compound assignments that declare `noStrict` remain excluded.
All twelve bitwise cases in the `compound-assignment-operator-calls-putvalue-lref--v`
series, the unsuffixed case, 1 through 3, and 14 through 21, also declare `noStrict`.
Their original sloppy variants remain excluded in the complete report.

The 42 generated and 18 explicit strict target errors returned parse-phase SyntaxError
with zero harness scripts evaluated.
Node's V8 parser independently confirmed the expected parse result for all 454 strict
sources, including the seven operator productions in direct and parenthesized form.
The 38 BigInt and eight class computed-name cases stopped during source compilation.
The full selection separately records all 24 bitwise private-reference assignments as
unimplemented.
In 336 shard cases the pinned `assert.js` completed and the pinned `sta.js` threw
TypeError while assigning the inherited frozen `Object.prototype.toString`, before
any test body or prescribed include ran.
The other 12 harness errors are the existing compiler source limit for four generated
tables in each of the three shift directories.
The native release conformance gate remains unsatisfied.

The full comparison preserved all 103,719 selection rows and case metadata.
Exactly 432 rows changed from profile 21, all previously unimplemented.
The 60 parse negatives passed, and 372 scripts reached the unchanged `sta.js` and stopped
there, including 36 outside the shard.
Source-only probes confirmed that all 36 compile under profile 22 after stopping
during compilation under profile 21.
All previously passing cases retained their replies.
Every attempted shard row matches its full profile 22 row.

#### Native body diagnostics

Separate diagnostics used the unchanged bodies, `assert.js`, any prescribed includes, and
the exact `Test262Error` constructor from `sta.js`.
These diagnostics omit full `sta.js` initialization and contribute zero official passes.
Of the 336 bodies that officially reached `sta.js`, 220 completed normally in the
diagnostic, including all three bitwise coalescing companions, all six property-key-once
cases, and the object computed-name case.
The other 116 returned ReferenceError.
They use `Boolean` or `Number` globals, which separate probes found unavailable in both
profiles 21 and 22.

#### Frozen native build

The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-bitwise-native.YDVxlJ` contains the frozen build
inputs based on `fa0b8d4ff8b2beec36675e2f2ba2cab8ac67d2d1`, input hashes, read-only native
executable, reports, selection audit, row comparison, and diagnostics.
Both runs verified the Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and
corpus tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The selector SHA-256 was `9bd9735e5b4f991965bb7cfbcbc7f19c7f0bc16c1ef517c25b49bff2283baab9`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `e5f7fcce996e64cee7be4fd9af2224f9ded5bb156a8475e5d452041759dede01` |
| `source.sha256` | `7c819c5b2f5d3d935c60b1e919398ca086aa2bcc940c19a5c58675df2a8e27f5` |
| `native` | `3b3999e4ead3c41a62d82b9650b0ce2cb537442ba728595314f01aa4cf55c853` |
| `full-native.json` | `5e5bdb69fd50ac67687c8e2b8cdc61ed758c862c50c5913930d6187cd35f87a9` |
| `shard-native.json` | `250d07beabe162fe56b50de3138a7e1fd74b3c22e22ad90476ed0767966b65a4` |
| `profile21-to-22.json` | `65f16e100b048f48aece759ec0bc826a185ac32bd3deb8f92fde96ea2b63e691` |
| `nonselected-cases.json` | `d780761e5be6ea3f2a7ae1db01a77d96511f676617490c35eb4156fc4905fd9c` |
| `diagnostics.json` | `6dbd5e0a611246068bbf630fe029cafb1a943a53141644cbf7ee364be29668e8` |
| `outside-shard-probes.json` | `cc14ffb67ac730f423fe0c7d4b38c4b7f79aaf35a55d16f0933a6da250976d7b` |
| `source-limit-probes.json` | `f35c7026cf9d2d1329a783d883ab8e331050682631e8463bceeec51e1ee452a6` |
| `wrapper-probes.json` | `4dc11ed471f346e43336996c909a170285cb94077056b679d7ee4a6ee0ffdfe6` |
| `v8-parse.json` | `17d03f77cca661df6b9bf7b89a78e4810f6dd0ce69f53cca3e07bb6eb73aa028` |

From the extracted archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile22-native.XXXXXX)
cp "${CARGO_TARGET_DIR:-target}/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 22 \
  --shard bitwise-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 22 \
  --report "$run/full-native.json"
```

### Profile 21 Number exponentiation

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 295 | 18,567 | 19,502 | 133.86 s | 1 |
| `exponentiation-development` | 80 | 13 | 8 | 59 | 3.04 s | 1 |

The shard covers all 44 strict exponentiation and 28 strict `Math.pow` variants, the
property-key-once compound-assignment and object computed-name cases, and six generated
assignment-target cases.
All seven unary-left negatives and all six generated negatives passed with a parse-phase
SyntaxError and zero harness scripts evaluated.
The negative sources and harness files retain their pinned bytes, and Node's V8 parser
independently confirmed the expected parse result for all 80 strict sources.

The eight unimplemented shard cases stop during source compilation.
Seven need BigInt and `exp-operator-precedence-unary-expression-semantics.js` uses general
bitwise NOT.
The full selection retains the four strict `left-hand-side-private-reference-*-exp.js` cases
as unimplemented separately from the shard.
In the 59 shard harness failures, the pinned `assert.js` completed and the pinned `sta.js`
threw TypeError while assigning the inherited frozen `Object.prototype.toString`.
The test body and prescribed includes follow that failing step.
The native release conformance gate remains unsatisfied.

The full comparison preserved all 103,719 selection rows and case metadata.
Exactly 74 rows changed from profile 20, all previously unimplemented strict variants.
Thirteen are the shard's parse negatives and 61 now stop in the unchanged `sta.js`,
including 31 cases outside the shard.
Source-only probes for all 31 confirmed that their strict sources contain `**` and compile
on profile 21 after stopping during compilation on profile 20.
Every attempted shard row matches its full profile 21 row.

#### Native body diagnostics

A separate diagnostic used the untouched upstream bodies, `assert.js`, the prescribed
includes, and the exact `Test262Error` constructor from `sta.js`.
This diagnostic omits full `sta.js` initialization and contributes zero official passes.
Fifty-six invocations returned normally, including the property-key-once and
computed-name companions.
The other three reached `propertyHelper.js`, whose initialization threw ReferenceError.
The `length.js` and `name.js` bodies expect configurable descriptors, and `prop-desc.js`
expects a writable and configurable `Math.pow` property.
Direct locked reflection showed all three descriptors as non-writable, non-enumerable,
and non-configurable, with the expected values.
The `not-a-constructor.js` helper catches the TypeError from the unavailable
`Reflect.construct`, including for a valid constructor, so its normal completion cannot
verify the helper's constructor oracle.
A separate direct `new Math.pow()` probe returned TypeError.

#### Frozen native build

The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-exponentiation-native.FF56O0` contains the frozen build
inputs based on `c6ae433ea82bfbc9871ad191ef8e75356ffff492`, input hashes, read-only native
executable, reports, row comparison, and diagnostics.
Both runs verified the Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and
corpus tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The selector SHA-256 was `8c36028e25931a52ecbb705f27330af76213b58eb2be55da93aca5fe19dc3846`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `0baddec51f72808945670e46f6fa350ea21122c77e258b4a82c3b9c474882e89` |
| `source.sha256` | `b96ce95b9e56c175887f478cf04b52af1a2c197fa8d6a875263f1084d9fa9f2d` |
| `native` | `d966e8047ee95572bfdd85d12e9eafd3393af02e0694701e87678e6055864e47` |
| `full-native.json` | `b179a740807cbeb83ba1915cb93fa7c313cd2c5a8ebfe49712448cae843d8aec` |
| `shard-native.json` | `27159515b7864181760f9da6557cdf5e701a8df1928d75d98d9758ca05b68454` |
| `profile20-to-21.json` | `91ea53a78bb8c679b5819efcc11c2e62d95d3e2c5e6045f4926bbc77be7e0f03` |
| `diagnostics.json` | `ab0ff7cf7d2aaa582c168c973a7481cdfe5e7f12f2e623f88be799dacca7cd77` |
| `outside-shard-probes.json` | `43fa75e40d3778cd21fb3abf1fa0cf806349551032a07077ba23508e0a539c1f` |
| `locked-probes.json` | `efaed9e496dfa56c852cd4735c1c7080f9fa563d16a606a9a088d3b9287db22a` |
| `v8-parse.json` | `f7077f0353d08817199b9b667b4bde265544a06ffc233f07d3d07953abaf807d` |

From the extracted archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile21-native.XXXXXX)
cp "${CARGO_TARGET_DIR:-target}/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 21 \
  --shard exponentiation-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 21 \
  --report "$run/full-native.json"
```

### Profile 20 nullish coalescing

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 282 | 18,641 | 19,441 | 124.97 s | 1 |
| `coalescing-development` | 32 | 10 | 3 | 19 | 6.12 s | 1 |

The shard covers the 24 strict cases under `test/language/expressions/coalesce/`,
plus the conditional and object computed-name fixtures and six generated assignment cases.
The full comparison preserved all 103,719 selection rows and case metadata.
Exactly 29 rows changed from profile 19, all previously unimplemented strict variants
in the focused shard.
Ten returned parse-phase SyntaxError with zero harness scripts evaluated and passed.
They cover all four unparenthesized mixes of coalescing with logical AND or OR and all six
generated coalescing assignment-target cases.
The generated variants retain their `generated` flags and have no coalescing feature tag.
Node's V8 parser independently rejected those ten exact strict sources and accepted the
other 22.

The other 19 changed rows reached the pinned upstream `sta.js`.
The pinned `assert.js` completed, and `sta.js` threw TypeError before any test body or
prescribed include ran.
Every attempted shard row matches its full profile 20 row.
The strict Annex B `emulates-undefined.js` case retains its `IsHTMLDDA`
host-capability exclusion.
The generated class computed-name and logical `??=` cases retain their previous outcomes.
The native release conformance gate remains unsatisfied.

#### Native body diagnostics

The three bitwise cases still stop at source compilation, before harness execution.
Of the 19 scripts that reach `sta.js`, 16 unchanged bodies completed with the pinned
`assert.js` alone.
The abrupt-completion body completed with the pinned `assert.js` and the exact
`Test262Error` constructor extracted from `sta.js`.
The two `onlyStrict` proper-tail-call cases reached the call-depth limit with the unchanged
`assert.js` and their prescribed `tcoHelper.js`.
These diagnostics omit full `sta.js` initialization and contribute zero official passes.

#### Frozen native build

The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-coalescing-native.TzwlgU` contains the archived build inputs based on
`f0d90f8059b773f501f213bc6fd679a91923b62f`, input file digests, read-only executable, reports,
exact row comparison, and diagnostic replies.
Both reports used selector SHA-256
`2cc92372c145ced5a09cdfb3107a3d9eb51b97cf1d44711e085b5223e5df707e`
and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `295e3b31b6c621e217b91df7a3c7abca9bfb19ff8d78541e927f96de35310d7e` |
| `source.sha256` | `057f5a40df52425a9b8f29bd4c686bd0f3efd8972bc877d7e677c19a21dbd060` |
| `native` | `3995ee8f0e66d793cbb964d6eb59c00c5c70ee9db2d2a12cceeb64e5c87015de` |
| `full-native.json` | `230d2ebd09d8fa5d7d6cd29c68bd26855b6962a77d578ef8d7cf4731db937521` |
| `shard-native.json` | `6a451843f06b7f32b5821057578fa5b699e11042832a43796e330eeb3f3b65fd` |
| `profile19-to-20.json` | `1d0f52ca2c5e667a852d0c0b129a468b85c6abc6f639db5c3b097ce21bbb5280` |
| `diagnostics.json` | `f3e4a387d29d2d797124c744aea695f201de31b1db53bbb0668f7d1b2dc020cc` |
| `v8-parse.json` | `7a22095dd17bf4c090de9577f03c33933030e310ca1c4dee0bc8ceb870e5b33d` |

From the extracted archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-coalescing-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile20-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 20 \
  --shard coalescing-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 20 \
  --report "$run/full-native.json"
```

### Profile 19 guest Symbols

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 272 | 18,670 | 19,422 | 129.56 s | 1 |
| `guest-symbols-development` | 478 | 0 | 143 | 335 | 4.23 s | 1 |

All 103,719 full case rows and adapter replies match profile 18.
The 272 full passes remain parse-negative SyntaxError cases.
Every attempted shard row matches its full profile 19 row.
The shard covers the admitted strict Symbol builtin and SpiderMonkey Symbol directories,
plus strict language, conversion, reflection, Array and Map cases selected by Symbol API call patterns.
There are no changes to the full selection or exclusion rules.
The existing strict `realms.js` and `well-known.js` staging cases keep their respective
`compartment-source-fixture` and `compartment-fixture` selection reasons.
Both stop during harness setup.
The strict `toPrimitive.js` staging case remains excluded under
`lockdown-frozen-primordial`.

The pinned `assert.js` completed and the pinned `sta.js` threw TypeError before the
test body or any prescribed include in 335 shard cases.
Separate source-only probes confirmed that all 143 remaining shard scripts stop during
source compilation.
The native release conformance gate remains unsatisfied.

Separate diagnostic runs sent the unchanged body and pinned `assert.js` for 254
synchronous shard cases with no prescribed includes or negative expectation, omitting
`sta.js` in both profiles.
154 bodies completed normally on profile 19 after returning `unimplemented` on profile 18.
These include Symbol uniqueness, registry hits, wrapper descriptions, computed accessors,
own-symbol reflection, and Map lookups with different key types.
Seven completed normally on both profiles.
The remaining 93 returned a throw or `unimplemented` on profile 19.
The diagnostics contribute zero official passes.

The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-symbols-native.hnToFe` contains the archived build
inputs based on `782d3ba10a1360db2523eb7305250429ca1bd346`, input file digests,
read-only executable, both reports, the exact row comparison, and diagnostic replies.
Both reports used selector SHA-256
`6f4b34a7cd6cc6d3509b9e6b2769b8e46d9d2565a7e68181f0fdcf2e052f378c`
and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `63f22a44e1e82530d6382a8ebe6a09e95d7fb6edffba5d6b2f2289118ab2ffab` |
| `source.sha256` | `44545662a93a19a342c75d936267429f59e4c7a5c4403402b7e2396b9a472549` |
| `native` | `02be6805e91f353e45b6d3c4be7860eb310a407114374adf0806617e037dd497` |
| `full-native.json` | `03b61324f9a8c3ebdd84e8a7a40f421d6999b7cadbc1577060edb98a6a49f7da` |
| `shard-native.json` | `d6a8997702b3be86d9d9b45cb3e4d692c6d238c6b6d956fed4a23640928b2477` |
| `profile18-to-19.json` | `37517e5f3dc66819f61f5a7bb8ace1921282415f10551d2defa5c3eb0985b570` |
| `assert-only-diagnostics.jsonl` | `54648de9c1b4702dc9e9eefe47acd595411ce1882b7a68ccb369c75fcd439f3f` |
| `source-only-diagnostics.jsonl` | `848c77962ce482d98b2fce6bdaf5341315062342847b88385013a00852979f70` |

From the extracted archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-symbols-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile19-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 19 \
  --shard guest-symbols-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 19 \
  --report "$run/full-native.json"
```

### Profile 18 Array methods

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 272 | 18,670 | 19,422 | 118.09 s | 1 |
| `array-methods-development` | 263 | 0 | 5 | 258 | 4.32 s | 1 |

All 103,719 case rows and adapter replies match the profile 17 native report.
The 272 full passes remain parse-negative SyntaxError cases.
The shard selects 29 `Array.isArray`, 186 `forEach`, 23 `push`, and 23 `pop` cases, plus
the ordinary `Object.defineProperty/15.2.3.6-4-58.js` descriptor case and the
`Math/f16round/value-conversion.js` case.
It preserves the existing frozen-primordial exclusion for
`test/built-ins/Array/prototype/push/length.js#strict`.
All attempted shard rows match their full profile 18 rows.

The original `assert.js` completed and the original `sta.js` threw TypeError before the
test body or any prescribed include in 258 cases.
Five cases stopped during source compilation.
Under `test/built-ins/Array/prototype/`, these are `pop/clamps-to-integer-limit.js`,
`pop/length-near-integer-limit.js`, `push/clamps-to-integer-limit.js`,
`push/length-near-integer-limit.js`, and `push/throws-if-integer-limit-exceeded.js`.
Each contains exponentiation. Source-only diagnostics compile each after substituting
an exact literal for `2 ** 53`.
The official suite retains the original sources and release denominator.
The native release conformance gate remains unsatisfied.

In separate diagnostics, omitting `sta.js` let the original f16round data and 56-value body
complete on profile 18 with the installed `forEach`.
The original property helper still fails on the missing `Function` global.
With a temporary Function prototype binding and `sta.js` omitted, its unchanged
ordinary descriptor body completes using the installed `Array.isArray`.
Both diagnostic bodies throw TypeError with the same diagnostic inputs on profile 17.
These probes contribute zero official passes.

The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-array-methods-native.jUy4j7` contains the archived source based on
`4b7b27069a4ed182f862b0b2a4afeb4fe865d373`, input file digests, executable, reports, exact comparison,
and diagnostic requests and replies.
Both reports used selector SHA-256
`b25ee537e28194a440b23c6b06006b09855784676ee34ebb1ab6b23c4df1ee69` and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `262b910227a608b6830e69fc902b7879ff05096912a2de0fdf751b42f9ffe6a4` |
| `source.sha256` | `c969b424c714f85515a2cc6dfa253409e6b02755f66f1cf260ba7a0c3949adda` |
| `native` | `f97ff6d0127a8da255d8e324fa1ff83e9575f78c15d44ff413c3df9db19bfada` |
| `full-native.json` | `52454a47830ceffa8b63d9bc1d976ef8657f5a4f5b8a510cc19e599ebea72270` |
| `shard-native.json` | `afb24afce1c2429a9f1eeca02f08ca8b493debf60fc0d3e9e3f49a28f469c894` |
| `profile17-to-18.json` | `37517e5f3dc66819f61f5a7bb8ace1921282415f10551d2defa5c3eb0985b570` |

From the extracted archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile18-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 18 \
  --shard array-methods-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 18 \
  --report "$run/full-native.json"
```

### Profile 17 Exact Math

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 272 | 18,670 | 19,422 | 123.33 s | 1 |
| `exact-math-development` | 137 | 0 | 0 | 137 | 3.37 s | 1 |

All 103,719 case rows and adapter replies match the profile 16 native report.
The 272 full passes remain parse-negative SyntaxError cases.
The focused shard selects all strict variants in the 13 installed method and eight
constant directories, the three Math root cases, and the ordinary
`Object.defineProperty/15.2.3.6-4-58.js` descriptor case.
All 137 shard rows match their full run rows.
The original `assert.js` completed and `sta.js` threw TypeError before the test body
or any prescribed include in every shard case.
No selection rule or release denominator changed.
The native release conformance gate remains unsatisfied.

At the corpus pin, all five `f16round` cases carry the `Float16Array` feature tag.
The files exercise `Math.f16round` and do not construct a Float16Array.
Three use `propertyHelper.js`, one uses `isConstructor.js` with its
`Reflect.construct` dependency, and `value-conversion.js` uses the 56-value
`byteConversionValues.js` dataset and `Array.prototype.forEach`.
The shard retains all five cases and the frozen descriptor cases.

Separate native diagnostics omitted `sta.js` to locate later blockers.
In profile 16, the original `propertyHelper.js` prefix failed at its eager
`Math.max` capture. In profile 17, the same prefix succeeds through that capture
and first fails at the missing `Function` global on the join-uncurrying line.
A temporary diagnostic Function prototype binding allowed the original helper to
initialize. The ordinary descriptor body then hit the missing `Array.isArray`
dependency and completed only after that captured dependency was supplied.
The original float conversion data initializes in profile 17, and the original
body completes after supplying an own `forEach` loop for the data Array.
These diagnostics contribute zero official passes.

The bundle at `/private/tmp/pigiron-math-native.HF5tFL` contains the archived build inputs,
a file hash manifest, read-only native executable, both reports, exact comparison,
and diagnostic requests and replies. It captures the working tree based on
`3c2f546112ff4e5628151d561387622faf267459`.
The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
Both reports used selector SHA-256
`44c9ff8c98b93aeeb035eafb438fb8d816fb461314ff298b9a283c96d66b5b9b` and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `22a6e8694f54553d4dc0473975ad46b0c57d46c16931e1d150d68f0556c26a4a` |
| `source.sha256` | `b2dbd29c57b9969486cdbd392b3cb709418982b93a28e0288aa3b8ea05adecba` |
| `native` | `c77cccee36d066e9e5b6033d9b398877a6b1f6cb05103d3dd422dbc44c4350b9` |
| `full-native.json` | `264ceb0fa79d1ad778700873cc190abb5aff5552a492234130fd6ef2cd765742` |
| `shard-native.json` | `b48d4b8db1e54486480dda26fb93f03426aadbb12b1f1eca351a89286016c720` |
| `profile16-to-17.json` | `37517e5f3dc66819f61f5a7bb8ace1921282415f10551d2defa5c3eb0985b570` |

From the extracted archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile17-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 17 \
  --shard exact-math-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 17 \
  --report "$run/full-native.json"
```

### Profile 16 object methods

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 272 | 18,670 | 19,422 | 141.05 s | 1 |
| `object-methods-development` | 289 | 40 | 40 | 209 | 4.18 s | 1 |

The comparison with profile 15 covers all 103,719 case rows and their adapter replies.
1,758 scripts newly compiled and reached the unchanged `sta.js` TypeError.
51 further cases gained a certified parse-phase SyntaxError pass.
Source-only native probes reproduced both sets of transitions.
Each new SyntaxError matches the pinned case's parse-negative metadata, was reported
before any harness evaluation, and was independently rejected by Node's Script parser.
All other rows match the profile 15 report exactly.
The native release conformance gate remains unsatisfied.

The 19 prior object-literal companions are part of the 289-case shard.
Of these, 18 now reach the original harness and one, `__proto__-permitted-dup.js`,
still stops during compilation and contains generator and async-generator methods.
The shard's 40 compilation stops include 30 parse negatives lacking an engine proof
and 10 cases without negative metadata.
No harness text was changed.
All attempted shard rows match their full profile 16 rows.
Both reports also match the earlier profile 16 freeze case by case.
A separate native probe distinguishes the final numeric conversion and typed-index fixes.

The bundle at `/private/tmp/pigiron-object-methods-native-final.kvAZba` contains the frozen source archive,
input file digests, executable, reports, exit statuses, exact changed rows and
the source-only admission and parser corroboration logs.
It captures the integration working tree based on `0e46b5fe5207b4867b1402b9b17cfe3aec363733`.
The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
Both reports used selector SHA-256
`cbeb3dbb98a46dd0beb634a244c1ceebada770a995e0922f3c9abcef1d1065fb` and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `1e081c73d8b494be22b62bc944ac5fb2539ad2e318c97253209d87dc3129accc` |
| `source.sha256` | `b26fbcb59eca587dab2060b8e200b1831511c6e03447c7923f46807a3ea1465d` |
| `native` | `99aacbfefa7c00a15cf009da0c54d4bccde95a3177312290259930af31b7e0a9` |
| `full-native.json` | `749a41984494279317874709a5ed201a65ec1fc175995dba4c1c8a79d8624c8a` |
| `shard-native.json` | `9f75ebf3fbde629af92a43e74146eed56fd232bb863bd2a47afabc35ad9d556d` |
| `profile15-to-16-full.json` | `a169ed53ce6527d2964099ee29ec7028e26d87168345168d3f40100cf3008cf4` |
| `certified-syntax-full.json` | `c25ac6da60a769ad6b744a6cb7e2898d1f060212b3a418c11fe235b4e16a0139` |

From the extracted source archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked --offline
run=$(mktemp -d /tmp/pigiron-profile16-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 16 \
  --shard object-methods-development --report "$run/shard-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 16 \
  --report "$run/full-native.json"
```

### Profile 15 object rest and spread

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 221 | 20,479 | 17,664 | 120.42 s | 1 |
| `object-rest-spread-development` | 126 | 1 | 41 | 84 | 5.29 s | 1 |

Of the 103,719 rows compared with profile 14, 54 strict scripts now compile and reach
the unchanged harness failure, and one strict parse negative now passes.
The 54 newly compiled scripts include 42 object-spread companions, six dedicated
`__proto__` cases, and six built-in or staging cases.
Source-only native probes reproduced each transition.
The unmodified `assert.js` completed and `sta.js` threw TypeError before the test body
in all 54 cases and in all 84 shard harness failures.
The 41 remaining shard cases stop in source compilation, including the six object-rest
assignment-cover parse negatives.
All attempted shard rows match their full profile 15 rows.

The new pass is `test/language/expressions/object/__proto__-duplicate.js#strict`.
The native compiler certified `DuplicateProtoSetter` at bytes 657–668 on the second
quoted key after inserting the normal strict directive.
The adapter reported a parse-phase SyntaxError with zero harness scripts evaluated.
A separate compiler probe kept the corresponding assignment cover unsupported.
All 221 full passes are parse negatives, and the native release conformance gate
remains unsatisfied.

The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-object-rest-native-final.q9NMF9` captures the
working tree based on `24d44e9403bcabc4a553ee7ae69bd4260e367716`, the input hash
manifest, the read-only native executable, both reports, and the exact changed rows.
Both runs used selector SHA-256
`100e4a0ba592a3f34d7ea6d58ee643fc84e085b3011e8a42c795fdbf536dd559`
and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `f939b8a8a5b4f35404f6e2ea72e68493f129778aa230114079e1ab270f381bb4` |
| `source.sha256` | `13240b5081e9eaac8aceec11a1e3bb57c352c20f39cead9533a46d958a64e883` |
| `native` | `9035269f512f5e002d12e14813796da69131407e072d01a40ffa878fe4de31dd` |
| `full-native.json` | `a76a8a21065e258bbbfe6ad8f2c6f96a582353019c6849aa0af2e058b0f48e38` |
| `shard-native.json` | `de8a2caf3c1fbeac292c8902707d43cdc028db8a583777dc8d9e6c05cdc270bb` |
| `profile14-to-15.json` | `b4b0cee32b61328161d72cfbe9274fec15b7b2aad8984e877406972c8a45fa83` |

From the extracted source archive with the repository's Node dependencies available,
build and freeze the native executable for the pinned corpus above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked
run=$(mktemp -d /tmp/pigiron-profile15-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 15 \
  --report "$run/full-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 15 \
  --shard object-rest-spread-development --report "$run/shard-native.json"
```

### Profile 14 iterable spread

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 220 | 20,534 | 17,610 | 114.77 s | 1 |
| `spread-development` | 123 | 0 | 63 | 60 | 5.52 s | 1 |

The comparison with profile 13 covers all 103,719 rows.
Exactly 125 strict cases changed from unimplemented to harness error.
Source-only probes confirmed that each of those scripts now compiles.
The pinned `assert.js` completed and `sta.js` threw TypeError before the body in
all 125 cases, including 60 from the spread shard.
The remaining 63 shard scripts still stop during source compilation.
Their feature tags include 57 object-spread and six generator cases.
Each attempted shard row matches its full profile 14 row.
The full and shard rows also match the pre-optimization profile 14 reports exactly.
The 220 full passes are parse-negative SyntaxError cases.
The native release conformance gate remains unsatisfied.
The [spread execution](../tests/spread_execution.rs) and [restart cost](../tests/spread_cost.rs)
tests exercise the operations and exact rollback behavior in the locked Realm.

The native release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-spread-native-final.NIKH9T` contains the
archived source, manifest of input hashes, read-only executable, both reports,
and the exact changed rows.
It captures the integration working tree based on
`5b7a7609010895638d289ee639bafd5782a03475`, including the runtime's cached
enclosing-builder entry and byte totals for quota checks.
Both reports used selector SHA-256
`689b333415a0a310b8667c8d5dfd8f4469ee97b954ea3b8f08d0be445eeab282`
and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `46de9de32f659350d24ef939c2ec8f902ac176d116cc30042f5e441612312e75` |
| `source.sha256` | `3712079b71d308b0e840f9efce22a835a82cd13e60fcafacf8fdb8640d74731f` |
| `native` | `14d216a430226f26684906bf283496d8f7de1c05b3ae7262f46a9356bfec5c48` |
| `full-native.json` | `3826b52ce35d4595ddfc26c2bf130a581fef900ae387c4024cddb1691fb37260` |
| `shard-native.json` | `db3a8bc67901482bface97532d64a7514384507b2f16d47804ad4b17fee90db4` |
| `profile13-to-14.json` | `ac7b1e655144d1b6c003e5be5caad94af84367abf75dbfaf2de5e7b46e5e1869` |

From the extracted source archive with the repository's Node dependencies available,
build the native executable and copy it to a dedicated run directory.
Use the pinned corpus from the setup above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked
run=$(mktemp -d /tmp/pigiron-profile14-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 14 \
  --report "$run/full-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 14 \
  --shard spread-development --report "$run/shard-native.json"
```

### Profile 13 bound functions

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 220 | 20,659 | 17,485 | 132.32 s |
| `bound-functions-development` | 97 | 0 | 5 | 92 | 5.31 s |

All 103,719 full rows match the profile 12 native report, with zero changes to selection,
outcomes, or adapter replies.
All 220 passes are parse-negative SyntaxError cases.
Each attempted bind shard row matches its full profile 13 row.
The original `assert.js` completed and the original `sta.js` threw TypeError during
initialization in 92 cases.
Five cases stopped at source compilation before harness execution.
These are `S15.3.4.5_A16.js`, which uses a RegExp literal, and the four
`instance-construct-newtarget-*.js` cases.
A separate control sent the unchanged `assert.js` and `sta.js` with a minimal body and
reproduced the same harness failure.
The native release conformance gate remains unsatisfied.
The [native bound-function integration tests](../tests/bound_functions.rs) exercise
guest behavior, fuel, and SQLite restart under the locked Realm.

The release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4.
The bundle at `/private/tmp/pigiron-bound-native-final.IUzGVU` contains the frozen source
archive, read-only native executable, reports, and complete comparison against profile 12.
The archive captures the integration working tree based on
`c418e8ef4c03c9405ac1bf828d7fa2a10c7d54bb`.
Both runs used selector SHA-256
`0681b1fe6c24d8fcc6d08ee02430f2f8b3a27510082d1592b28da3af5f06e3f6`
and verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `86dc99e9e8abc7c3f8b8478cbd71761f1a5e24cbbe87168ee8f7b034ba6daa5f` |
| `native` | `0c2570770c96422c7ca0c55a08b0c995aa1104da5950b5b5ed9a0ad5b13343fc` |
| `full-native.json` | `2c8d96bd432ddeaa7499786551662af71b96c30b6dc40f4a9b187ed0723434d5` |
| `shard-native.json` | `c5032f4781fbf7f8d49de0e785cfd9847b767bddeb9f48cd7a3fb060443904d4` |
| `profile12-to-13.json` | `37517e5f3dc66819f61f5a7bb8ace1921282415f10551d2defa5c3eb0985b570` |

From the extracted source archive with the repository's Node dependencies available,
build the native executable and copy it to a dedicated run directory before either run.
Use the pinned corpus from the setup above.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked
run=$(mktemp -d /tmp/pigiron-profile13-native.XXXXXX)
cp "$CARGO_TARGET_DIR/release/pigiron-test262" "$run/native"
chmod a-w "$run/native"
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 13 \
  --report "$run/full-native.json"
node "$runner" --corpus "$corpus" --engine "$run/native" --script-profile 13 \
  --shard bound-functions-development --report "$run/shard-native.json"
```

### Profile 12 Object reflection keys

| Native release run | Attempted | Passed | Unimplemented | Harness error | Elapsed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full selection | 38,364 | 220 | 20,659 | 17,485 | 119.05 s |
| `reflection-keys-development` | 58 | 0 | 0 | 58 | 3.36 s |

All 103,719 full native rows match profile 11 case for case, including selection,
outcomes, and replies.
The 220 passes are parse negatives.
The reflection shard attempts 45 `Object.getOwnPropertyNames` cases,
12 `Object.getOwnPropertySymbols` cases, and one `Object.defineProperty` case.
Each shard case matches its full native row.
The original `assert.js` runs and the original `sta.js` throws TypeError before
the test body in all 58 cases.
The [native integration tests](../tests/reflection_keys.rs) exercise reflection in
the locked Realm.
Both official runs exited with status 1 and the conformance gate remains unsatisfied.

The native release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4 for the runner.
The source archive in `/private/tmp/pigiron-reflection-native-final.7uh9E9`
captures the working tree based on `ebb97b92160c82d4f98eeeca4a5b043f714321f3`, including
the runner and Cargo lockfile.
The selector SHA-256 was `8b50bb0e53b278b6ef9fa4a47471cc2adaeb35dd64b5e86c3748e7a0d5d207ba`.
Both reports verified corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `4025bbd934a3c70e7dea0d62497078d43f81a068fa8e5bd1e1c5e445654da980` |
| `native` | `c58edd88202132c703de623480e0fb3c24e7c6c5b919e0729cc026cd98a3b522` |
| `full-native.json` | `def0bc553faf4ab99fe292de55c82a8f57155fc2c7a7f501c1c28fd22c91e84c` |
| `shard-native.json` | `81c2f51b9912387eea9b8b78d7c268197186606bad76913cb8ea1d6b8510b061` |

From the extracted `source.tar`, with the repository's Node dependencies available,
build and run the native executable against the pinned corpus.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-reflection-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked
runner=rust/pigiron/conformance/test262.mjs
native="$CARGO_TARGET_DIR/release/pigiron-test262"
node "$runner" --corpus "$corpus" --engine "$native" --script-profile 12 \
  --report /tmp/pigiron-profile12-full-native.json
node "$runner" --corpus "$corpus" --engine "$native" --script-profile 12 \
  --shard reflection-keys-development --report /tmp/pigiron-profile12-shard-native.json
```

### Profile 11 synchronous `for-in`

| Run | Attempted | Passed | Unimplemented | Harness error | Elapsed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Native, full selection | 38,364 | 220 | 20,659 | 17,485 | 112.06 s |
| Native, `for-in-development` | 97 | 22 | 38 | 37 | 2.97 s |
| Chrome, `for-in-development` | 97 | 22 | 38 | 37 | 51.64 s |

All 103,719 selection rows match profile 10.
Exactly 58 previously unimplemented variants now pass and 405 now reach the unchanged
upstream `sta.js`, which throws TypeError after `assert.js` runs.
All other outcomes and replies match profile 10.
All 220 passes returned a parse-phase SyntaxError before harness evaluation.
The new passes have specific compiler diagnostics for invalid loop heads or labelled control
transfers.
As an independent check, Node's V8 parser rejected 57 of the 58 exact strict sources.
It accepted `for (f() in [1]) {}`, which the strict Test262 case and ECMAScript 2025
[early errors](https://tc39.es/ecma262/2025/multipage/ecmascript-language-statements-and-declarations.html#sec-for-in-and-for-of-statements-static-semantics-early-errors)
reject because a direct call is invalid under
[AssignmentTargetType](https://tc39.es/ecma262/2025/multipage/syntax-directed-operations.html#sec-static-semantics-assignmenttargettype).
V8 accepted the sources for all 405 cases that newly reached the harness error.

The native and Chrome shard rows match after normalizing the browser user agent, and all
attempted shard rows match the full native report.
Of the 38 unimplemented shard cases, 36 expect a parse-phase SyntaxError.
The 37 harness errors stop before the body, including all four cases tagged `for-in-order`.
The runs exited with status 1 and the conformance gate remains unsatisfied.

The release [delivery-cost tests](../tests/for_in_cost.rs) measured store traffic and fuel
under `pigiron-script-work-11`.
An interior wake with 16 or 32 candidates used 166 fuel and 259 read and 47 stage requests.
Holding the key fixed and growing its inline value from 1 to 32,768 UTF-16 code units yielded
identical traffic and fuel, including 10,669 bytes of read keys and payloads.
Breaking after the first key used 64 fuel and 70 read and 20 stage requests at both 1,000 and
1,000,000 accessible indexed values.
The tests measure initial capture and final retirement separately and check repeated wakes,
rollback, and reopening SQLite.

The runs used Rust 1.91.1 on arm64 macOS, Node v22.23.4, and headless Chrome 158.0.8127.37.
The frozen build inputs, binaries and reports are in
`/private/tmp/pigiron-for-in-official-final.sartMx`.
The source archive records the Rust working tree based on `49b88f4a7e130372080ecf5b25649d241cedce4b`.
It includes the runner and the committed Cargo lockfile.
The runner recorded selector SHA-256 `f6f38738827d8c042a880bab5f4e0a8120727f773123590b9df3f5d063ac4f71`
and corpus tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Input or report | SHA-256 |
| --- | --- |
| `source.tar` | `c90db7971dd1645a3388cde3b638e0304774f811b4d63c6210c15e7669c1e8b3` |
| `native` | `90d51ea18e6024e7e3889aa418fb547fccd332a92ef48c1bca881faa7f47997f` |
| `engine.wasm` | `59a311f96772cfaf868d84a420f4c5685c02364c9d08599c4762a696879f1113` |
| `browser-adapter.mjs` | `1257b719e09a6434a689f31e880115a12f1a9652a63b1b6ccf184e7a159ba316` |
| `full-native.json` | `1fb8a3062f6fee14585d3bdddbb408a2d60bf638eac86655f5366c6b8e523c70` |
| `shard-native.json` | `85d9177267a3c9c3f5ea8f85b6af7ab6370a83c304a856acc18d306e7f3cf9f5` |
| `shard-chrome.json` | `d0bc514617a9782b201a7df7f32fbab41cf3010563021fb87d05eab57137a957` |
| `cost.log` | `d44d420d45497e31553e946a7864026ba5e4442429e60dab45837eac2c8e3489` |

From the extracted `source.tar`, with the repository's Node dependencies available and the
same pinned corpus, build both binaries and run profile 11 explicitly.

```sh
export CARGO_TARGET_DIR=/private/tmp/pigiron-for-in-target
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked \
  --target wasm32-wasip1
runner=rust/pigiron/conformance/test262.mjs
native="$CARGO_TARGET_DIR/release/pigiron-test262"
wasm="$CARGO_TARGET_DIR/wasm32-wasip1/release/pigiron-test262.wasm"
wasm_sha=$(shasum -a 256 "$wasm" | cut -d' ' -f1)
node "$runner" --corpus "$corpus" --engine "$native" --script-profile 11 \
  --report /tmp/pigiron-profile11-full-native.json
node "$runner" --corpus "$corpus" --engine "$native" --script-profile 11 \
  --shard for-in-development --report /tmp/pigiron-profile11-shard-native.json
node "$runner" --corpus "$corpus" --engine rust/pigiron/conformance/browser-adapter.mjs \
  --engine-arg "$chrome" --engine-arg "$wasm" --target browser --engine-build "$wasm_sha" \
  --script-profile 11 --shard for-in-development --report /tmp/pigiron-profile11-shard-chrome.json
cargo test --release -p pigiron --locked --features native-sqlite --test for_in_cost -- --nocapture
```

### Combined profile 9 and binding syntax diagnostics

The combined binaries were built from a working tree based on
`4db1562453da996a4a39da4975b7c3b55e46b1aa` with the profile 9 implementation
and the entropy-free manifest initialization recorded in `06e0d7fcb`.
Copies of both binaries are in `/private/tmp/pigiron-profile9-combined-build`.
The native executable SHA-256 was
`86cc7452f61b72cdf4db7d76d3f8389cf6777a9e91f54de43025cabe20541237`.
The `wasm32-wasip1` executable SHA-256 was
`a5102d917703b2d89d09fac1a8075316fd7d80e51f54eadc3db3a02d9e5c8c11`.
These runs use the same corpus, selector, and browser adapter as the isolated profile 9 runs.

The full native run attempted 38,364 variants and recorded 162 passes,
21,122 unimplemented cases, and 17,080 harness errors.
All 103,719 selection rows match the isolated profile 9 report.
Exactly 73 variants moved from unimplemented to passed, with every other outcome and reply
matching the isolated report.
All 73 are parse negatives that returned SyntaxError before harness setup.
Of these variants, 57 have a comma after a binding rest element and 16 have a local strict
directive in a function with a non-simple parameter list.

The `binding-pattern-development` shard on headless Chrome 158.0.8127.37 passed
seven of 19 variants, recorded 11 upstream `sta.js` TypeErrors, and left one
generator-formals case unimplemented.
Five of the seven passes were unimplemented in the isolated profile 9 run.
All five returned a parse-phase SyntaxError before evaluating any harness script.
Their outcomes and replies match the corresponding full native rows.

Both runs exited with status 1.
The full native and Chrome shard JSON reports are in `/private/tmp`.

| Report | SHA-256 |
| --- | --- |
| `pigiron-profile9-combined-full-native.json` | `c92a6081a43123dceed009dd0abe69e2a4d29dbe482e18c49203e91d4d3a4701` |
| `pigiron-profile9-combined-binding-chrome.json` | `e912559ffe9d601633a7495a0bc1bb9558a8dce139b2d536e36db344e5781d52` |

Reproduce the parse rejection for an array binding rest followed by another element in a
`for-of` declaration with the same pinned corpus and combined native build.

```sh
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine target/release/pigiron-test262 --script-profile 9 \
  --case 'test/language/statements/for-of/dstr/let-ary-ptrn-rest-not-final-id.js#strict'
```

### Profile 8 and earlier

The profile 8 release binaries were built from a working tree based on
`169b57bb9d387eefaf7c1934acd8aba57b85424c` with uncommitted changes.
The native executable SHA-256 was
`ffa305a00a270ad2fa8c67ea1788023b173b167e3c3d20e3cf1e45abfea5eadf`.
The `wasm32-wasip1` executable SHA-256 was
`14af3b2559f3ebaff60364898cf97c4bc895795a22a65fba1ae24bad250c28c8`.
The selector SHA-256 was
`2c4368edab31d660fa3f5024ef876d7b392729e53d8981b178570653d71ab8e2`.
The browser ran Google Chrome 158.0.8127.37 in headless mode.

The profile 8 full native run tried the same 38,364 variants as profile 7.
The single newly passing variant was
`test/language/statements/async-function/early-errors-declaration-await-in-formals-default.js#strict`.
It checks that an ordinary async function rejects an AwaitExpression in a formal default
during parsing.
Another 1,262 variants moved from unimplemented to the existing `sta.js` TypeError.
Of the 6,553 selected variants tagged `destructuring-binding`, 1,136 reached that harness
failure and 5,417 remained unimplemented.
The full run recorded 17,034 instances of that harness failure, 44 source-limit cases, and
two artifact-limit cases.

All 19 binding-pattern cases were in the profile 7 native selection.
Both adapters passed the same two parse negatives for a non-simple arrow or async arrow
parameter list with a local strict directive.
Profile 7 already passed both.
Eleven cases moved from unimplemented to a TypeError in the unchanged upstream `sta.js`
after the adapter evaluated upstream `assert.js`.
Five parse negatives still lack a syntax error proven by the adapter.
The remaining case includes generator and async generator formals, which require their
own execution support.

The profile 7 release binaries were built from a working tree based on
`2ef463d6bab4716ac003197c6872546764de4942` with uncommitted changes.
The native executable SHA-256 was
`f26aacc67176d80610ad5c590a7ed990460df3de36e3e1e6b022327bc1ae0930`.
The `wasm32-wasip1` executable SHA-256 was
`3e6200d3adc0b294083c10893f493b8e446fe92292b60b4ac071f38184074513`.
The browser ran Google Chrome 158.0.8127.37 in headless mode.

The profile 7 full native run passed 88 parse-negative cases.
The adapter executed the unmodified upstream `assert.js` and its `assert.sameValue` check.
In 15,772 variants, the upstream `sta.js` threw while assigning an inherited frozen
`toString` during harness initialization. Another 44 reached the source limit and two
reached the artifact limit. The [lockdown decision](../spec/decisions/prototype-overrides.md)
records the user-visible behavior at issue.
The full native selection included 179 strict variants under `Map` and
`MapIteratorPrototype`. The harness stopped 175 of them and four were unimplemented.
The selection excluded 33 later-edition cases, one cross-Realm case, and one GC case
from those directories.
The Map shard covers iterable construction, SameValueZero, receiver checks, insertion order,
live mutations during traversal, and iterator completion.
For every Map shard case on native and Chrome, the upstream `assert.js` ran and the upstream
`sta.js` threw `TypeError` before the adapter reached the test body.

Focused adapter tests exercise state shared by harness and test scripts, isolation between
cases, parse-only handling, runtime throw classification, Promise-job drain, and fuel exhaustion.
The Map integration test also checkpoints a suspended Map loop awaiting `Promise.all`,
reopens the checkpoint, and verifies the loop resumes with the aggregate result.
The focused Chrome probe observed the Promise reaction's effect through the subsequent harness
script and returned normally after evaluating both harness scripts.
The exclusion ledger, ECMAScript coverage, and the full browser run remain outstanding.

## Profile 62 exact applicability

The profile 62 [exact exclusions](profile.json) cover the 23 strict positive variants
that reported a parse-phase SyntaxError before the original harness in the
[hashbang qualification](../spec/registries/script-hashbang-comments.md#full-original-corpus).
The selector checks the exact path, strict variant, explicit profile 62 and SHA-256 of the
original source bytes. It also verifies the full pinned corpus tree.

| Reason | Strict variants | Required behavior |
| --- | ---: | --- |
| `annex-b-regexp-syntax` | 13 | Optional ES2025 B.1.2 RegExp syntax |
| `unicode-version-regexp-alias` | 8 | Unicode 17 `Script` or `Script_Extensions` aliases for Beria Erfe, Sidetic, Tai Yo and Tolong Siki |
| `unicode-version-source-identifier` | 2 | Unicode 17 private identifiers requiring U+1ACF in `ID_Continue` or U+088F in `ID_Start` |

The [strict RegExp grammar](../spec/decisions/regexp-frontend-v1.md) omits
[optional Annex B extensions](https://262.ecma-international.org/16.0/index.html#sec-regular-expressions-patterns).
The project pins Unicode 16 for [source identifiers](../spec/registries/strict-parse-slice.md)
and [RegExp properties](../spec/registries/regexp-unicode-properties-16.md).
The four script values and their aliases were introduced in
[Unicode 17](https://www.unicode.org/versions/Unicode17.0.0/).
The exclusions are limited to the original source paths listed in the selector.
Other Unicode 17 membership tests keep their existing applicability and require separate review.

Pass `--inventory --script-profile 62` to reproduce the profile 62 selection.
The selector SHA-256 is `8b3ef1ac58eec3f8690270862e6ae42fa7f750604d1d4c8f1213423b75d4a368`.
Of 103,719 entries, 38,140 are selected, 65,011 are excluded, and 568 await classification.
Compared with the previous selector, only those 23 strict rows changed.
The default and profile 61 inventories matched all previous selection rows, including
each sloppy companion.
In an isolated copy, one mismatched rule digest left its case selected.
The whole-tree hash check rejected a modified corpus.

The historical `regexp-audit` table still verifies its 2,369 reviewed IDs.
Its profile 62 execution includes the applicable 2,348 original variants.
The native replay with the hashbang qualification executable recorded 279 passes,
1,703 harness errors and 366 unimplemented variants in that shard.

The full native replay with the same executable changed exactly those 23 records.
All other 103,696 original report records matched the hashbang qualification.
The full report records 3,476 passes, 33,903 harness errors, 761 unimplemented cases,
and zero failures among the 38,140 selected variants.
The report SHA-256 is `1afd357154bdf4b8883cbf2feebeaaf59af58c28f023e6dce096a6ec3bfe8bcd`.
The exclusion ledger review remains open.

## Profile 63 exact applicability

The initial full native comparison at profile 63 used the selector
`afdad22707e33962a7fb06248eb7ae97d7f9f1ae09034f3fa1a697af6bd06fc1`.
It recorded 3,535 passes, 33,903 harness errors, 702 unimplemented cases and
23 failures among 38,163 selected variants.
The original report SHA-256 is
`a5edc686943b00296240b0e8a0f346e9e5e8dbcf968b6828549fb9c1c628ef29`.
Compared with the corresponding profile 62 original run, the 23 failures were
the exact variants already excluded by its strict RegExp and Unicode 16 rules.
All other case records matched.
The native adapter SHA-256 was
`cfb1c9b033e214abcb26518400fad44c893c20714066f8f267f0bc62df93b690`.

The same 23 strict originals are outside profile 63's language.
Both profiles select the same [strict RegExp property frontend](../src/regexp.rs)
and use the same [Unicode 16 identifier tables](../src/syntax/identifier_data.rs).
The 23 rule digests matched the pinned source bytes, and each original source
with the strict directive produced a parse-phase SyntaxError before harness
evaluation in the native profile 63 adapter.
The rules list both profile IDs explicitly and still require the exact path,
strict variant and source digest.
All 103,719 selection records matched their previous inventories for profile 62,
profile 61 and the invocation without a profile.
Only those 23 strict records changed for profile 63.
Replacing one rule digest in an isolated selector restored only that strict
original to selection.
The updated selector SHA-256 is
`d8c1d4d4f482f4a0202a53cec731f1f2d53d29e337d6b704ac7b1b8a031d2f9d`.

Run the full original selection with the native development adapter and the pinned
corpus root:

```sh
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine "$native" --script-profile 63 --report "$report"
```

The native replay attempted 38,140 originals and recorded 3,535 passes,
33,903 harness errors and 702 unimplemented cases.
All 103,696 unaffected case records matched both the initial profile 63 run
and the profile 62 comparison.
The remaining 23 records match the profile 62 exclusions with profile 63
as the reported profile.
The final report SHA-256 is
`28e06c4cc8cd21d3e83230d0098796ec49e22cf7ae5c73507b1cc5833b60e040`.

### Entries and values applicability review

The following review applies to the strict variants under
`test/built-ins/Object/entries/` and `test/built-ins/Object/values/` at the pinned
corpus revision.
It preserves their selection and the [original shard observations](../spec/registries/object-enumeration-qualification.md#development-shard-observations).

| Original filename | SHA-256 under `entries/` | SHA-256 under `values/` |
| --- | --- | --- |
| `tamper-with-global-object.js` | `4f0a9bd02c8733a08a30d313aff90d98a20c78a52c19976b22b0b86892ffdd31` | `f6ba4fe0aa65d7e7eccd05aa36bbe029e85dc6331387d9dbcf1da425dd146d03` |
| `tamper-with-object-keys.js` | `a4c468f52c462cd7fcbfb03858d3534ff45be295305c3741215173617b539dd2` | `1ebdff3185c63ad0f600d55112ecf80950362df21c51c6bcfe1d026a32787aac` |
| `function-length.js` | `ac02075b1a22504ea658d0e336fe4794e3726cbe716ff5d4cc981fec47da10c2` | `5c930b6619f2bec404ccb537e82b43f899dac04fe29b311cef407c85885c173c` |
| `function-name.js` | `e2316adaa33a949fcc49a4c4c899927219ab002be8ecabee121c396ab10659dc` | `5af980ebc12a0d3b1713680f9acee21c8316765d267dd993b37f0036151281a8` |
| `function-property-descriptor.js` | `dd3403b9ea96e4f93967a3863e5c008fec20b9450ca8674d01c9009bf7c816da` | `85ff278f14030210bb901921a419ce97cd8c4d6394229a19d6544921a151d463` |

- The two global-Object cases remain unclassified for runtime compilation.
  The original source with an empty harness throws runtime ReferenceError at
  `Function('return this;')()`, before the write and independence assertion.
  A separate strict assignment to `globalThis.Object` throws TypeError.
  The global's own data descriptor is nonwritable and nonconfigurable.
- The two Object.keys cases fail during the original `sta.js` setup.
  The own-method diagnostic reaches the body and throws runtime TypeError at
  `Object.keys = fakeObjectKeys`.
  The original source with an empty harness reproduces that TypeError.
  The own `Object.keys` data descriptor is nonwritable and nonconfigurable.
- The six metadata cases fail during the original `sta.js` setup.
  The own-method diagnostic reaches `propertyHelper.js` and fails during its
  initialization with ReferenceError.
  The helper's first `Function.prototype.call.bind(...)` capture separately
  produces the same ReferenceError.
  Each method has the expected own name and length values, with both properties
  nonwritable and nonenumerable.
  The locked profile makes both properties nonconfigurable, where the originals
  require configurability.
  The corresponding own Object constructor rows are nonenumerable, and the locked
  profile makes them nonwritable and nonconfigurable where the originals require
  writability and configurability.
  The exact descriptor-value checks remain applicable, so the six mixed cases
  remain selected.

The original `sta.js` and `propertyHelper.js` SHA-256 digests are
`1930c54af79455c484799f43e9a28e2b2f15c40d0917c9941ca54e26db243f35` and
`e2c648048dd2e51b393f1a65391d7348e148ac3646b38f34ae169790f513692e`.
The original shard report SHA-256 is
`1d44f45abac1c7dd545635b6e84b9b9352e2c43f095d435a10003bb2635cced3`.
The separate own-method diagnostic report SHA-256 is
`33c203e8f8370bf242b47fcc3a54f98ea45dca95394378cd8cf8894916967c92`.

An empty-harness probe captured the two static methods and `Array.isArray`
before introducing local bindings named `Object` and `Array` with throwing keys
and constructor functions.
Both captured methods still produced native Arrays with the expected contents,
including the nested entry Array.
The source-only and own-method diagnostics contribute zero original passes.
