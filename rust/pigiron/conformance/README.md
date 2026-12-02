# PigIron Test262

The [Test262 contract](../spec/nodes/test262.md) defines the strict ECMAScript 2025 Script
denominator under the [locked Realm profile](../spec/decisions/realm-capabilities.md).
The runner uses the official, pinned tests and harness sources from
[TC39 Test262](https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735).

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

Omit `--shard` to attempt all selected variants for the target.
Use `--case 'test/language/expressions/delete/identifier-strict.js#strict'` to reproduce
one case.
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
runtime with Script execution profile 6 (iterators and Promise statics).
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
`source`, `async`, `raw`, and, when present, `negativePhase` (`parse` or `runtime`).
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

## Native and browser development results

The pinned inventory contains 54,137 files and 103,719 variant or fixture records.
The selector currently identifies 38,353 runnable variants, 64,571 exclusions, and 795
unclassified variants awaiting review. A source-level review of 87 host-dependent cases
admitted 56, excluded 29, and left two mixed species cases open.
The other 793 outstanding cases concern runtime string compilation.

At commit `8440021f6` the profile 6 native adapter attempted all 38,353 selected variants.
It passed 88 parse negatives, returned unimplemented for 22,784 cases, and recorded
15,481 harness failures. Of these, 15,435 stopped at the inherited `toString` assignment
in the upstream `sta.js`, 44 reached the source limit, and two reached the artifact limit.
On the 18-case `language-development` shard, Chrome matched the native outcomes case by
case, with two passes, three unimplemented cases and 13 harness failures.

The profile 2 and profile 3 native and headless Chrome 158.0.8127.37 `language-development` runs attempted
the same 18 variants and agreed case by case.
Two passed on each target, both strict early-error tests for deleting an identifier.
The remaining 16 were unimplemented on each target.
There were zero harness errors or timeouts.
A full native run using the profile 3 adapter attempted all 38,297
provisionally selected variants.
Two passed, 38,253 were unimplemented, and 42 hit compiler source limits, recorded as
harness errors.
There were zero unexpected completions or timeouts in the full native run.

The profile 5 adapter compiled the unmodified upstream `assert.js`, `sta.js` and
`doneprintHandle.js`. It executed `assert.js` and its `assert.sameValue` check.
With ordinary and async arrow lowering and verified early-error diagnostics, the full
native run produced 88 passes, 22,747 unimplemented results, and 15,462 harness errors
across the same 38,297 selected variants. All 88 passes were parse-negative cases.
The first profile 6 native run against the earlier 38,297-case selection produced the same totals.
Of the harness errors, 15,416 stopped in `sta.js` at its assignment to an inherited
frozen `toString`. The rest reached a source limit (44) or artifact limit (2).
The [open lockdown decision](../spec/decisions/prototype-overrides.md) records this
compatibility choice.
Native and Chrome agreed on every case in the eight-variant `arrow-development` shard.
Four parse negatives passed. The four executable cases stopped during harness initialization.
The earlier profile 5 run of the 18-variant `language-development` shard yielded 2 passes,
5 unimplemented results, and 11 harness errors on each target.
Focused adapter tests exercise state shared by harness and test scripts, isolation between
cases, parse-only handling, runtime throw classification, Promise-job drain, and fuel exhaustion.
The focused Chrome probe observed the Promise reaction's effect through the subsequent harness
script and returned normally after evaluating both harness scripts.
The exclusion ledger, ECMAScript coverage, and the full browser run remain outstanding.
