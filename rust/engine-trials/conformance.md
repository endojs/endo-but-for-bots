# Paired strict Test262 and application trials

December 6, 2026. Native Darwin arm64.
This is the language and application portion of [decision trial 3](../pigiron/ENGINE-DECISION.md).
The trial used fresh memory realms.
The [grouped rollback check](rollback.md) covers persistent state separately.

## Inputs and execution

| Input | Identity |
| --- | --- |
| PigIron | `efcc278d14db35747edaa42bb299a534eaf45c01`, profile 69, `strict-core-v1`, stock `pigiron-test262` with `conformance-cli,native-finalization` |
| IronHorse | `017ebfbe424fdb575b5e151d6496b8ef79774171`, platform Math, native `lockdown()`, [trial adapter](conformance/ironhorse-paired.rs) using the revision's compiler and interpreter |
| Test262 | `380d42b73e4b386bdd4364655ca130b03c3ba735`, verified tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Build and host | Rust 1.91.1, locked offline release builds, no optional deterministic Math in IronHorse, macOS 26.6.2, Node 22.23.4 for bundle generation and SES controls |

The recorded PigIron adapter SHA-256 is
`135adb2d723f2b14ed1d56aeb65a48c30ebb9e0fe5f8c34c5dd9e5f591b5b2e0`.
The IronHorse adapter SHA-256 is
`8d941b5f49ca83e18ec013bfaf7c2a5e4c79d93aced2966e556e7ba7f9a33851`.
The IronHorse crate links the XS oracle from Moddable
`23b4d6b0a65f35209d9118c4c13c6c9b3e68784d`.
The trial adapter executes each test with the IronHorse compiler and VM and makes no oracle
calls.

The profile 69 selector admits 38,181 strict Script variants.
The selection also contains 26 raw variants, which this run left out so every body could be
strict.
The selector excludes 64,944 variants and leaves 568 unclassified across all modes.
Within the strict column it excludes 11,513 variants, including 5,664 associated with later
editions, 3,405 Intl cases, 911 module or dynamic-import entries and 613 shared-memory entries.
The common selection is PigIron's provisional profile 69 denominator.
An unrestricted IronHorse language inventory could select different cases.

The [driver](conformance/paired.py) resolves each case by path and variant, logs a digest
of the original file and the executed body, and logs ordered hashes of the harness scripts.
It inserts the strict directive after any hashbang and normalizes a leading UTF-8 BOM
the same way as the repository selector's decoder.
Every execution starts with a fresh realm, compiles the body before setup, and executes each
helper as its own Script in the same realm.
Parse negatives never execute a helper or body.
The two locked arms per engine start with the original `assert.js`, `sta.js`, async print handler
if requested, and explicit includes.
The diagnostic replaces just the `sta.js` inherited assignment with the own property
used by PigIron's
[earlier development run](../pigiron/conformance/README.md#full-selection-own-method-diagnostic).
The unlocked IronHorse control runs the original helpers.
All helpers run as strict Script in these five arms.
The stock IronHorse walker runs its original helpers before locking and permits sloppy helper
code, so its lockdown totals represent a different setup.

Both locked realms freeze `Object.prototype`, reject a strict inherited write to its
`toString`, and accept defining a new own method.
They differ elsewhere.
IronHorse's locked realm retains `Function`, supports runtime compilation through
`Compartment.evaluate` and exposes more typed array constructors.
PigIron intentionally requires a source grant and omits the `Function` global.
Its missing `Float64Array` is an implementation gap.
IronHorse installs its test-only `$262.detachArrayBuffer` hook.
Each adapter installs a print latch for the async lane.
A normal return without the required async signal fails.

PigIron used one million fuel credits per Script.
IronHorse used its default one million slot and 256 MiB chunk ceilings, an 8 MiB native
thread stack and a meter interval of 50 million computrons whose host refuses at the
first check.
Each subprocess had a five-second wall bound.
The budgets use the engines' own units.
IronHorse's runtime-negative check identifies error types by native construction identity.
The stock PigIron adapter also reports native error types.
Twelve cases expect the JavaScript-defined `Test262Error`, which these host checks cannot
identify by construction type.
Substituting a native error sentinel through an additional helper makes all seven
line-terminator cases pass in both engines.
The other five are Annex B comment cases that both engines still reject.
This control leaves the reported Test262 verdicts as observed.

## Test262 outcomes

The run attempted all 38,181 variants.
The [compressed verdict matrix](conformance/verdicts.tsv.gz) has one row per
path, variant and test kind, with a status for each arm.
Its SHA-256 is `76ce7d5e43eb709a5f9dbdb975cc81d7e8b246818b4f2da3c9730300a3ced29d`.
The reproducible JSON Lines output includes source and harness digests and has SHA-256
`fb6cbda8c1da1789122eac8c5fd58205931bf9198a70340c810cd7c1b9209f3f`.
A separately executed language shard repeated all 19,738 language variants.
Body and harness hashes matched, and every repeated verdict matched in every arm.
A body-level compiler `source limit` counts as a resource result even when the input
is within 65,536 bytes.
The adapter uses that label for token and other compiler bounds too.

| Arm | Passed | Failed | Harness error | Unimplemented | Resource or refusal | Engine error | Timed out |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| PigIron, locked, original | 3,524 | 23 | 33,961 | 617 | 56 | 0 | 0 |
| IronHorse, locked, original | 3,929 | 80 | 34,167 | 4 | 1 | 0 | 0 |
| PigIron, locked, own-method | 24,943 | 5,900 | 6,125 | 666 | 547 | 0 | 0 |
| IronHorse, locked, own-method | 33,485 | 4,186 | 0 | 4 | 505 | 0 | 1 |
| IronHorse, unlocked, original | 36,666 | 1,005 | 0 | 4 | 505 | 0 | 1 |

Pass counts by expected execution phase and async mode.

| Arm | Positive sync | Positive async | Parse negative | Runtime negative |
| --- | ---: | ---: | ---: | ---: |
| PigIron, locked, original | 0 | 0 | 3,524 | 0 |
| IronHorse, locked, original | 0 | 0 | 3,929 | 0 |
| PigIron, locked, own-method | 17,553 | 3,855 | 3,524 | 11 |
| IronHorse, locked, own-method | 25,203 | 4,343 | 3,929 | 10 |
| IronHorse, unlocked, original | 28,277 | 4,450 | 3,929 | 10 |

The positive cases comprised 29,645 synchronous and 4,580 asynchronous tests.
There were 3,932 parse negatives and 24 runtime negatives.
The locked original arms share 3,521 passes, all parse negatives.
Strict setup stops in `sta.js` with a `TypeError` on 33,961 PigIron cases and
34,167 IronHorse cases.
A separate 2,634-case hash-stratified sample using IronHorse's sloppy helpers but still
locking before them passed 2,336 cases against 478 with strictly
compiled helpers on those same paths.
The sloppy assignment can be silently ignored.
Those results do not change the strict pair.

| Own-method verdicts, locked | Both pass | PigIron only | IronHorse only | Neither passes |
| --- | ---: | ---: | ---: | ---: |
| All | 24,626 | 317 | 8,859 | 4,379 |
| Positive sync | 17,366 | 187 | 7,837 | 4,255 |
| Positive async | 3,729 | 126 | 614 | 111 |
| Parse negative | 3,521 | 3 | 408 | 0 |
| Runtime negative | 10 | 1 | 0 | 13 |

| Selected area | Cases | PigIron locked own-method | IronHorse locked own-method | IronHorse unlocked original |
| --- | ---: | ---: | ---: | ---: |
| language | 19,738 | 17,134 | 19,327 | 19,524 |
| built-ins | 17,057 | 7,302 | 13,188 | 16,011 |
| annexB | 223 | 15 | 80 | 103 |
| staging | 1,048 | 426 | 781 | 914 |
| harness | 115 | 66 | 109 | 114 |
| Array | 2,937 | 1,823 | 2,317 | 2,866 |
| String | 1,201 | 228 | 1,002 | 1,198 |
| TypedArray | 1,430 | 0 | 986 | 1,287 |
| Map | 168 | 101 | 121 | 168 |
| ArrayBuffer | 182 | 25 | 133 | 182 |
| Promise | 639 | 388 | 503 | 629 |
| RegExp | 1,859 | 880 | 1,109 | 1,219 |
| FinalizationRegistry | 43 | 30 | 31 | 41 |

After the own-method change, PigIron's first failing helper was `propertyHelper.js`
with `ReferenceError` in 4,127 cases, `testTypedArray.js` with `ReferenceError` in
1,749 and `resizableArrayBufferUtils.js` with `ReferenceError` in 185.
The first helper reads `Function.prototype`, while the typed-array helpers read absent
constructors including `Float64Array`.
The separate portable helper diagnostic takes the real Function prototype from a function
expression, leaving the absent global and the original descriptor assertions in place.
Across all 4,146 selected tests that include `propertyHelper.js`, PigIron then passed
**2,605**, failed 1,401, had 134 remaining helper errors and reported six unimplemented.
IronHorse retained every outcome from its own-method arm in that subset, with 2,725
passes and 1,421 failures.

The unlocked IronHorse control passes 3,185 cases that its locked own-method arm
does not pass, including 1,249 whose locked reply explicitly reports descriptor
attributes.
For example, the pinned `Map/prototype/clear/clear.js` requires configurable and writable
intrinsic properties that the locked realm freezes.
The positive results also expose implementation gaps.
For `String.prototype.trim` and `split`, 125 and 91 variants respectively fail on PigIron
while passing on locked IronHorse after helper setup.
Direct probes confirm those two bindings are absent in PigIron.
The diagnostic resource rows include 448 PigIron fuel exhaustions and
455 IronHorse heap-ceiling stops.
Those outcomes have a different cause from an unexpected exception or failed assertion.
The single timed-out path, `staging/sm/TypedArray/sort_large_countingsort.js`, also timed out
with a 12-second bound in each IronHorse arm that reached its body.

## Application bundles

The [bundle generator](conformance/bundles.mjs) used the real Endo bundler in both
`endoScript` and `getExport` modes with `elideComments`.
The trial appends only the format's documented namespace invocation, export check and
a checked application call.
Node/SES verified the same calls.
The unmodified sources were generated at `017ebfbe42`.
The six smaller sources were byte-identical when generated at `efcc278d1`.
The latter checkout's installed dependencies lacked two `@endo/memoize` workspace links
needed for the counter bundle.
The alternate checkout supplied those links.

| Application | Generated source bytes, `endoScript` / `getExport` | PigIron 69 | IronHorse |
| --- | ---: | --- | --- |
| Endo demo JSON reexport, checks `meaning === 42` | 3,020 / 3,176 | Pass both | Pass both |
| `@endo/cache-map`, two-entry Map-backed LRU with a hit and eviction | 7,547 / 7,703 | Pass both | Pass both |
| `@endo/base64`, encode and decode a six-byte `Uint8Array` and compare bytes | 13,185 / 13,341 | Initializes both, `TypeError` on encode | Pass both |
| Endo demo counter, creates an Exo and checks increments 1 and 2 | 443,851 / 444,007 | Source limit | Compiles in native locked realm. Both pass with the actual worker boot, which provides the SES `assert` required by `@endo/errors`. |

PigIron decodes the Base64 case successfully.
It lacks `ArrayBuffer.isView`, which the encoder's pure-JavaScript path calls via
`@endo/bytes`.
The [localization probe](conformance/probes.py) confirms the absent binding and restores
the expected round trip when it substitutes a brand check valid for this genuine input.
That source substitution has narrower semantics than `isView`.

The [application ledger](conformance/application-results.jsonl) records phase outcomes and
SHA-256 hashes of the executed Scripts and helpers.
Each application subprocess had a 20-second wall bound.

For application-scale inputs, the Thixotrope checkout at
`297fb4b1f824cabd5e1d84bac302471b9be3e46b` built its real `exec`, `session` and
`factory` bundles and its real IronHorse worker `boot.js` and `worker-peer.js`.
The locked native IronHorse adapter compiles all five.
The bare realm lacks the guest prelude on which the three app bundles depend.
The separate worker setup runs the real boot and peer scripts and verifies the dispatch
binding.
It then loads the [genuine guest prelude](conformance/thix-prelude.mjs) into a Compartment
using the worker's `Object.assign(compartment.globalThis, guestPrelude)` path.
The test checks the factory export, constructs the session spare maker and exec scope,
and checks the methods they expose.
The same guest checks pass in Node/SES and IronHorse.
Factory creation with remote powers, OCapN delivery, session work and checkpointing are
outside this application smoke test.

| Thixotrope script | Source bytes | Stock PigIron 69 | IronHorse |
| --- | ---: | --- | --- |
| Exec | 80,288 | Source limit | Loads and constructs `ExecScope` |
| Session | 242,441 | Source limit | Loads and constructs `SpareMaker` |
| Factory | 284,300 | Source limit | Loads and exposes `make` |
| Worker boot | 599,286 | Source limit | Executes with worker peer |
| Worker peer | 1,473,455 | Source limit | Exposes dispatch after boot |

The [admission probes](conformance/probes.py) confirm PigIron accepts a 65,536-byte Script
and refuses 65,537 bytes under otherwise identical input.
A non-tail recursive function completes with 64 live activations and fails at 65 with
`resource exhausted: call-depth`.
The tested IronHorse build accepts both source lengths and completes with 129 live activations.
PigIron also rejects a child compartment's unadmitted source with `SyntaxError`.
IronHorse returns 42 for the same source.
Thixotrope Exec's real `run` path uses runtime evaluation for submitted tool source, which
would require an admission and compilation design for PigIron in addition to larger bundles.

### Bounds diagnostics in disposable PigIron copies

With just `MAX_SOURCE_BYTES` raised to 2 MiB, the same five Thixotrope scripts and both
counter inputs still return `CompileError::SourceLimit`.
The profile 69 incremental parser independently caps its input at 8,192 tokens.
With the byte cap raised and that token ceiling raised to 262,144, the
[compiler probe](conformance/pig-compile-detail.rs) yielded the following.

| Input | Result after raising byte and token ceilings |
| --- | --- |
| Exec | Compiles 288 functions and 15,644 operations to a 104,265-byte verified artifact. Bare initialization then throws the guest guard's missing-prelude `TypeError`, confirmed by catching it and checking its message. |
| Session | Lowers 1,471 functions and 80,153 operations, exceeding the 65,536-op wire bound. |
| Factory | Lowers 1,129 functions and 52,631 operations. Its 284,314 UTF-16 units exceed the 262,144-unit source-digest bound before encoding. |
| Worker boot | Lowers 1,326 functions and 55,508 operations. Its 597,417 UTF-16 units exceed the same source-digest bound. |
| Worker peer, guest prelude and both counter formats | Compiler returns `Unsupported`. A scratch parser trace locates the first rejection at `debugger;` in `@endo/eventual-send`. |

The standalone `debugger;` probe reproduces the compiler rejection, while IronHorse
completes it normally.
The bounds builds changed only the two stated limits.
The parser trace logged the current token offset in a separate copy.

## Cost of closing representative gaps

* **Library method.**
  The Base64 probe traces a working real bundle down to the absent view brand test.
  For presently admitted `Uint8Array` objects, the predicate can use the existing object kind.
  Wiring the static intrinsic and its profile manifest, and checking forged prototypes and
  Proxy wrappers, appear sufficient for this bounded case.
  Additional view kinds still need their own support.
* **Callback reentry.**
  PigIron lacks `Array.from`.
  The pinned `built-ins/Array/from/iter-map-fn-err.js` checks that a mapper's exception closes
  the iterator exactly once and survives as the original exception.
  IronHorse passes and PigIron fails in the diagnostic.
  This needs more than exposing a method name.
  Reusing the existing iterator and callback machinery would still require constructor choice,
  property definition, exception precedence, accounting and rollback tests.
* **New durable state.**
  The resizable-buffer probe mutates a byte through one view, shrinks during
  argument coercion, observes an out-of-bounds fixed view, then grows and checks view bounds
  and zeroed bytes.
  Both engines pass the fixed alias control.
  IronHorse passes resizing and PigIron reports it unimplemented.
  PigIron would need buffer geometry, length-tracking views, coercion reentry, sparse backing
  updates, exact charging and persistence tests.
  Existing fixed-view persistence covers only part of this work.
* **Collection behavior across representations.**
  The pinned `Map/prototype/clear/map-data-list-is-preserved.js` asks whether a cursor is done
  immediately after a clear and passes on both engines after helper setup.
  A stronger probe clears the Map, inserts `y`, then advances the existing iterator.
  PigIron returns `y`. IronHorse reports completion with or without lockdown.
  Both engines keep a cursor that had already returned done finished after the insertion.
  IronHorse's `bulk.rs::clear_entries` explicitly empties the entry list and advances its
  generation.
  The pinned `resumed_cleared_cursor_stays_retired` snapshot test passed, carrying that
  behavior across reopen.
  A repair must preserve the logical position of live cursors before changing the
  collection storage layout or certifying checkpoint carry.

For the tested pre-existing application inputs, IronHorse's native engine and existing
worker boot cover a materially broader deployment path.
PigIron can already run a generated bundle with closures, keyed state and checked outputs
when it fits the admitted profile.
Raising a single bound does not bridge the measured application gap.

## Reproduction

Keep build and report output outside the source checkouts.
Use a pinned Test262 archive and the selector to create the verified inventory.
The [test driver](conformance/paired.py) and [summary tool](conformance/summarize.py) regenerate
the per-path results from the two binaries.
From this repository root, set `corpus` to the pinned Test262 tree and `iron_root` to
a disposable IronHorse source archive with its pinned dependencies.
Use absolute paths for both.

```sh
scratch=$(mktemp -d)
trial="$PWD/rust/engine-trials/conformance"
export CARGO_TARGET_DIR="$scratch/target"
pig_bin="$CARGO_TARGET_DIR/release/pigiron-test262"
iron_bin="$CARGO_TARGET_DIR/release/ironhorse_paired_strict"
cargo build --release --locked --offline --jobs 2 -p pigiron \
  --bin pigiron-test262 --features conformance-cli,native-finalization
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --inventory --script-profile 69 --report "$scratch/inventory.json"

# In a scratch archive of IronHorse's repository, with the pinned Moddable
# sources present at c/moddable, place the trial adapter under its bin directory.
mkdir -p "$iron_root/rust/engine/ironhorse-262/src/bin"
cp "$trial/ironhorse-paired.rs" \
  "$iron_root/rust/engine/ironhorse-262/src/bin/ironhorse_paired_strict.rs"
(cd "$iron_root/rust/engine" && cargo build --release --locked --offline --jobs 2 \
  -p ironhorse-262 --bin ironhorse_paired_strict)

gtimeout 2400 python3 "$trial/paired.py" --corpus "$corpus" \
  --inventory "$scratch/inventory.json" --pig "$pig_bin" --iron "$iron_bin" \
  --per-stratum 0 --jobs 2 --report "$scratch/paired.jsonl"
python3 "$trial/summarize.py" "$scratch/paired.jsonl" \
  --inventory "$scratch/inventory.json" --matrix "$scratch/verdicts.tsv.gz" \
  > "$scratch/summary.json"
```

Generate the small bundles with `node "$trial/bundles.mjs" "$endo_root" "$scratch/endo"`.
From the pinned host packages, run `scripts/bundle-guest.mjs --out "$scratch/guest" exec
factory session` and `scripts/bundle-ironhorse-worker.mjs "$scratch/worker"` using Node.
Run `node "$trial/thix-prelude.mjs" "$host_root" "$scratch/guest" "$scratch/worker"`,
then use `run-bundles.py --endo "$scratch/endo" --thix "$scratch/guest" --worker "$scratch/worker"`
with the same `--pig` and `--iron` arguments.
`probes.py` takes the same binary arguments and the Endo bundle directory.
Pass `--corpus` and `--inventory` to repeat the custom-error sentinel check.
Pass `--portable-property-helper --arms pig-own iron-own` to `paired.py` to repeat the
property-helper diagnostic.
Pass `--per-stratum 8 --arms iron-loose` to repeat the loose-helper sample.
For the bounds diagnostics, change the single constant in `compiler.rs` and, in a second
scratch build, the incremental token guard in `compiler/parser.rs`.
Link `pig-compile-detail.rs` against the scratch release `libpigiron.rlib` and pass the
same Script bytes on stdin.
