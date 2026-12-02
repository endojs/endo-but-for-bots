---
id: uint8array-iteration-test262
kind: registry
target: rust
depends: [script-uint8array-iteration, test262, sqlite, browser, script-iterators, heap-point-records]
affects: [TEST262-SELECT-1, TEST262-RUN-1, AOT-RESTART-1, HEAP-RECORDS-1, METER-SCHEDULE-1, BROWSER-PARITY-1]
---

# Uint8Array iterator qualification

## Official strict inventory

Use the [pinned revision](../sources.json) `380d42b73e4b386bdd4364655ca130b03c3ba735`
and inventory tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
For the `uint8array-iteration-development` shard select exactly
`test/built-ins/ArrayIteratorPrototype/next/Uint8Array.js#strict`.
The SHA-256 of that ID followed by LF is
`9e1967b19565da49917a0b3abe6d4265789bad75922fea6c96944b3d4884a917`.

Audit the following adjacent inventory against the unchanged corpus and standard harness.
The counts include the selected case and both ordinary variants.

| Paths relative to `test/built-ins/` | Total variants | Strict selected | Sloppy outside | Other strict outside this shard |
| --- | ---: | ---: | ---: | ---: |
| `TypedArray/prototype/{entries,keys,values,Symbol.iterator}/` | 120 | 0 | 60 | 60 |
| `TypedArrayConstructors/prototype/{entries,keys,values}/` | 12 | 0 | 6 | 6 |
| `ArrayIteratorPrototype/next/{Uint8Array,detach-typedarray-in-progress}.js` | 4 | 1 | 2 | 1 |

The 67 adjacent strict cases remain in the full release inventory with their own
applicability and outcomes. For slice reporting, assign these dispositions in order.

| Strict cases | Count | Independent boundary |
| --- | ---: | --- |
| Paths under a `BigInt/` segment or named `bigint-inherited.js` | 15 | Other typed arrays and BigInt support. |
| Remaining `detached-buffer.js` and `detach-typedarray-in-progress.js` | 4 | Detachment and the original harness detachment capability. |
| Remaining cases with the `resizable-arraybuffer` feature | 14 | Resizable backing, length-tracking views or out-of-bounds transitions. |
| The three `TypedArray/prototype/{entries,keys,values}/prop-desc.js` cases | 3 | Expect pristine writable, configurable primordial methods. They also include the all-constructor harness. |
| All remaining audited paths | 31 | Include the original `testTypedArray.js` harness. Its initializers require other concrete typed arrays, including Float64Array and Int8Array, even for cases whose body only inspects the abstract prototype. Some bodies also exercise other initializer overloads or Reflect.construct. |

Keep the fixed Uint8Array test and the original `testTypedArray.js` harness unmodified.
Replacing its constructor lists, inlining Uint8Array as a substitute, or reducing
includes gives diagnostic evidence only. Cover bad receivers, construction rejection,
alias identity and locked descriptors directly with the native controls below.

The exact strict staging IDs `test/staging/sm/TypedArray/entries.js#strict`,
`test/staging/sm/TypedArray/keys.js#strict`, `test/staging/sm/TypedArray/values.js#strict`
and `test/staging/sm/TypedArray/iterator.js#strict` retain their existing compartment-fixture
disposition. Keep the detachment boundary for
`test/staging/sm/TypedArray/iterator-next-with-detached.js#strict` in addition to its
existing fixture disposition. TypedArray constructor and other method cases remain
independently tracked. Audit newly executing paths across the full strict report,
including consumers that acquire the new default iterator.
Do not update the release denominator from development-shard coverage.

## Native qualification

Run identical official native shard and full strict reports for the predecessor and
profile 31. Record corpus, selector, runner, artifact and manifest digests.
The unchanged official Uint8Array test must pass in the new shard and its full report.
The predecessor must preserve its historical lack of the default provider and pass
its existing generic borrowed-Array control. Distinguish wrong completion,
unsupported body, harness failures and lockdown cases.

The initial profile 30 control with the unchanged runner fails in `sta.js` before
reaching the selected case. The pre-existing explicit own-method diagnostic reaches
the test body and reports runtime TypeError from the missing provider.
The direct native strict borrowed-Array control passes with a throwing named
length getter, a view that crosses a 4,096-byte boundary and live alias mutations.
Keep these as three separate observations.
The baseline native executable SHA-256 was
`ed7c642414949cf768179d160b5d321dbe7c438fbf8c08a7d70bbd8949d97f45`,
and the runner and selector SHA-256 values were
`5b42f7bd8992a6e45ad20629d9127b9fb05eac2ff39746fd08a15d46b20a353d` and
`78c7fb716a8fb67065282f7a7b0e0acada26ba77550ef6fe2c0f272f76842136`.
Profile 31 requires an unchanged-harness run to pass before receiving official
acceptance. A shared harness blocker remains a blocker even if an isolated native
control supplies matching iterator behavior.

### Ordered effects and compatibility

- Evaluate the strict registry vectors. Test all three providers on null,
  primitives, an ordinary array, a prototype-spoofing object and a genuine
  Uint8Array whose prototype has changed. Validate that invalid receivers emit no
  iterator, result or cursor. Check construction rejection, zero function lengths,
  names, exact own-key order, frozen descriptors, alias identity, shared prototype,
  independent cursors and fresh next results of the correct descriptor shape.
- In one isolate create two authorized compartments. Create aligned, overlapping
  and zero-length views in one and consume their methods or results in the other.
  Observe exact Array Iterator and method identities through authorized aliases.
  Reopen the same checkpoint with a runtime-only native process. Deny mismatched
  and absent grants. Control both old and new plain and consumer tuples in open
  and transfer, including retained canonical native Values and the exact schedule.
- Compare default acquisition by for-of, spread, array binding patterns and
  Promise.all. Add a visible own iterator getter and a guest-supplied return method
  to demonstrate inherited acquisition, call and close ordering. Verify that direct
  native values ignores that override. Compare independent copy versus alias results.
- With the views still fixed, redefine ordinary `length`, `byteLength`, `byteOffset`
  and `buffer` on the view to misleading data or throwing getters after iterator
  creation. Observe that key/value/entry counts and offsets follow the internal view.
  Include an empty view at the final offset and two views sharing a buffer but having
  different internal extents. No ordinary length or buffer getter is called.

### Native SQLite checkpoint and bound controls

- Use actual SQLite files and distinct processes. Hold one keys cursor and two
  independently advanced values/entries cursors over a nonzero-offset view whose
  byte range crosses a page boundary. Keep the original view reachable through a
  cursor. Suspend a guest async for-of body or generator yield between steps.
  In a new process mutate the upcoming byte through an overlapping view before
  resuming. Check a formerly absent page becoming present and an all-zero page
  disappearing. The first result and earlier side effects stay unchanged.
  Confirm home, precise output and order, restored aliasing, cursor continuation
  without another iterator acquisition, fresh entry arrays and terminal done
  results after release of the receiver.
- Trace logical StoreGroup reads after separating common Script, call and result costs.
  Expect one iterator header and cursor plus one view header and one backing header
  while active. Keys, first exhaustion and already-done results skip backing pages.
  Already done skips view and backing headers. A value or entry reads exactly its
  addressed page whether absent or present. Repeat with a short and maximum-sized
  backing and many unrelated cursor, object and buffer records. Record exact point
  keys, bounds and counts. Compare armed SQLite query or page probes where available.
  Any prefix or range acquisition fails this bound.
- Test exact and one-short fuel for creation, keys, values, entries, first exhaustion
  and already done. Cross each debit boundary including allocation and property
  construction, then compare committed Head, all logical points including allocation
  and cursor, and absent output before retry. Inject a storage failure after a byte
  mutation and during cursor/result persistence to check the same atomic boundary.
- Inspect the inherited cursor bytes at rest, including the one-byte completion marker.
  Mutate cursor width, kind, receiver, view/buffer relationship or page width one at a
  time. Require rejection at the applicable bounded cold-use or transfer boundary
  before committed output. A former receiver is unreachable from a completed cursor alone.

### Browser parity

After native acceptance, run the same strict shard using actual Wasm and compare its
case with the full-profile browser report. Transfer a suspended native SQLite
checkpoint into the browser and then back to a fresh native process. Preserve the
two overlapping views, iterator cursors and a guest Await or Yield across the round
trip. Change the upcoming byte through the alias on the opposite backend from where
the iterator was created. Check exact results, ordered effects, schedule and consumed
credit at equivalent frontiers. Retain malformed profile, manifest and cursor controls.

### Remaining mutable-backing controls

When a later scope admits detachment and resizable backing, run unchanged official
cases for that scope. Distinguish invalid receiver creation, an already exhausted
cursor, an active fixed view made out of bounds by shrinkage and a length-tracking
view. Observe current extent for an active cursor and recheck after regrowth.
Test an out-of-bounds call followed by restored bounds to ensure the index was not
consumed by the error. After a successful exhaustion step, growth never reactivates
the iterator. Repeat detachment and transfer before, during and after iteration.
These are independent release controls and supply no qualification credit for the
fixed-view slice.

## Frozen native results

The official profile 31 qualification remains blocked.
The frozen native release binary was built offline with the locked Cargo dependencies
from the profile 31 runtime and v15 manifest before profile 32 class work.
The predecessor uses the read-only binary from the
[profile 30 template qualification](template-literals-test262.md#frozen-native-results).
Both builds ran on Darwin ARM64 with Node 22.23.4 and a 5,000 ms per-case timeout.
The runner verified the pinned corpus tree before execution.
The runner and selector differ from the historical template qualification only by admitting
profile 31 on the command line and registering the Uint8Array iterator development shard.

### Full official inventory

| Profile | Attempted | Passed | Harness error | Unimplemented | Timed out |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 30 | 38,163 | 589 | 21,173 | 16,401 | 0 |
| 31 | 38,163 | 589 | 21,173 | 16,401 | 0 |

Both full runs exited with status 1.
The rerun of profile 30 matches the historical full report case for case.
All 103,719 case records, including selection classifications and adapter replies,
are identical between the matched profile 30 and 31 full runs.
The full inventory includes 64,942 excluded and 614 unclassified variants in both runs.
Of the rows classified as harness errors, 21,127 stop in `sta.js`, 44 hit the source
limit, and two hit the artifact limit.
There are no new wrong completions, body admissions or lockdown classification changes.
The [case ledger](uint8array-iteration-test262-cases.tsv) records the selected official
and diagnostic shard rows with exact replies.
There are no changed full-report rows to list.
The official shard row exactly matches the corresponding full-report row in each profile.

### Uint8Array shard and native controls

| Check | Profile 30 | Profile 31 |
| --- | --- | --- |
| Official strict shard | Harness error | Harness error |
| Own-method diagnostic | Runtime TypeError in body | Normal completion |
| Direct borrowed-Array control | Normal completion | Normal completion |

The shard's single strict case executes `assert.js` and then fails in the original
`sta.js`, where the assignment to `Test262Error.prototype.toString` encounters the
inherited frozen `toString`.
The adapter reports harness script 1, runtime TypeError and one evaluated script.
The case body never runs, so the official result supplies no body completion or
iterator conformance verdict.

The runner's existing own-method diagnostic adapts that assignment and runs both
harness scripts before executing the exact case body.
Profile 30 reaches the body but lacks the default provider and throws TypeError.
Profile 31 reaches the body and completes normally with both harness scripts evaluated.
The official shards and the profile 30 diagnostic exit with status 1.
The profile 31 diagnostic exits with status 0.
Submitting the same strict body with the original `assert.js` alone produces the
same body outcomes with one evaluated script.
These diagnostics remain outside the official totals.

The direct native control borrows `Array.prototype.values` over a genuine Uint8Array
view at byte offset 4,095 of a 4,097-byte backing.
It observes live writes through an alias on both sides of the page boundary, ignores
the throwing ordinary `length` getter, and exhausts normally in both profiles.

### Native Rust suite and checkpoint handoff

The all-features native Rust suite at `89657f49c` completed with 678 passed, zero
failed and 16 ignored. It includes cold SQLite iterator checks and the million-entry
object-key Map lookup. The Cargo log SHA-256 is
`db117037e828be07b40ef908f123ea3ca88c0923cef6b2c17a9d2d579e14d3ce`.
In a separate native SQLite handoff, the pending iterator settled at 130 credits,
rolled back at 129, and used 187 credits for the later verification. A retained
consumer reply consumed 1,202 credits. The native control SHA-256 is
`a0706894ffd8ed26f1b6407fdc518da62a6316d80b88b91a2eb6df5c2d9b4811`.
After the native suite passed, Chrome 158.0.8127.37 and SQLite exchanged the ordinary
and consumer checkpoints in both directions. The same outputs, fuel and stored
revision were observed on both targets.

### Replay

The reports, read-only binary, source snapshot, file digest list, comparison script and
native controls are in `/private/tmp/pigiron-uint8iter31-final.E7jBWI7y`.
The separately frozen baseline is in `/private/tmp/pigiron-template30-final.sX2oG3CV`.

```sh
run=/private/tmp/pigiron-uint8iter31-final.E7jBWI7y
baseline=/private/tmp/pigiron-template30-final.sX2oG3CV
runner="$run/source/rust/pigiron/conformance/test262.mjs"
corpus="$run/test262-380d42b73e4b386bdd4364655ca130b03c3ba735"
replay=$(mktemp -d)

for profile in 30 31; do
  engine="$run/pigiron-test262"
  if [ "$profile" -eq 30 ]; then engine="$baseline/pigiron-test262"; fi
  node "$runner" --corpus "$corpus" --engine "$engine" --script-profile "$profile" \
    --report "$replay/full-$profile.json"
  node "$runner" --corpus "$corpus" --engine "$engine" --script-profile "$profile" \
    --shard uint8array-iteration-development --report "$replay/shard-$profile.json"
  node "$runner" --corpus "$corpus" --engine "$engine" --script-profile "$profile" \
    --shard uint8array-iteration-development --diagnose-own-method \
    --report "$replay/shard-$profile-diagnostic.json"
done
```

The native binary in the frozen profile 31 snapshot was built with
`cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --offline --locked`.
The selector SHA-256 covers the runner and selector profile bytes concatenated in that order.

| Artifact | SHA-256 |
| --- | --- |
| Combined selector | `df41292f5b4e5caaf996af8bb8dd88ab9dd35a9012887a3ad1d4dad756b16184` |
| Runner | `38721e32ad672a2e51aa8a08f5855d109a14c4a49e0dd2f57a5352d4de6ce22e` |
| Selector profile | `a9933c571ba915b668cbe024c6ac3528358d52f6a2f95cf40247d1bfedb92470` |
| Frozen profile 30 release binary | `e9cbf25a33aa21f996ae3aef3f29d45d01574861db36447e2d87b3b78276f08b` |
| Frozen profile 31 release binary | `9fc1b167aa4e0802540e51d7db1f05fe972e7578669bea256a547b417b98cc57` |
| Profile 30 manifest crate source (v14) | `13ea1e29b8e95d308e29506699910aff48ca4cbc4f7bd18dbf60905169e43ffb` |
| Profile 31 manifest crate source (v15) | `fb9e6957768cdfe0655c8d198c952579f017616c22d0453ba539b9fb5e140b51` |
| Profile 31 source digest list | `e894bb8ffd355113c1fcb282b1338bde1d1e66d782a2bb9d540ab7e6c48b2ff9` |
| Selected Uint8Array case source | `2b1b6271db582cdfa4336ab2c52a73784eb5e27dd0953e68e4328e2de240add6` |
| Original `assert.js` | `206e274ca325eb8a652e3911c3fbd090e2480d11ed7579dc17a5d17a2360ed48` |
| Original `sta.js` | `1930c54af79455c484799f43e9a28e2b2f15c40d0917c9941ca54e26db243f35` |
| Historical `full-30.json` | `7f2e8a037600bfbce2b9dd8c8bcab4638dcebb0dc617de35a4695279aedb9759` |
| Matched `full-30.json` | `6d99588beca16e7f85aadd9a17db8eb701883fc216a3cd124140363ced8450cc` |
| `full-31.json` | `0aa3e7881204a185d668db4ce3afc02320a05861ff09218299cbf6cc1d37a637` |
| `shard-30.json` | `43c13914fa13405b80792f55808e9fbaf945875d4242eb7d6d278d7f00809e84` |
| `shard-31.json` | `028a3983c418c040ec4ad401b24f23f99ab155d97a25a0f7b38c5f4de576bc71` |
| `shard-30-diagnostic.json` | `cb2a5f9422ce08d25aef3551b91ec84d3b96f5ab4b24365baf95e1091958a4ec` |
| `shard-31-diagnostic.json` | `03a68911f07535fa74f3dd3d5bd4f085c7dd6b7ad088b25d393c1552e4b3ec77` |
| `controls.json` | `010f071b7aae2b18d0defcb352bbb97fa8f70f16b40406d0b4cf02295c9363c8` |
| Case ledger | `10606f5fae075e77b445e590398584d2f2ba512293c425ef575b7b8d86b5b625` |
