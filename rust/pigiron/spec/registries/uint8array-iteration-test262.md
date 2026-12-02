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
