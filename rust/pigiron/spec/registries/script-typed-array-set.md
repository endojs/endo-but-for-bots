---
id: script-typed-array-set
kind: registry
target: rust
depends: [typed-array-set, intrinsic-manifest-v22, script-large-byte-views, script-wire-evolution, sqlite, store]
affects: [TASET-ENTRY-1, TASET-TYPED-1, TASET-LIVE-1, TASET-LOCAL-1, TASET-WORK-1, TASET-REPLAY-1, TASET-QUAL-1]
---

# Candidate native Uint8Array set tuple

| Field | Native development candidate |
| --- | --- |
| Script profile | 51 (TypedArraySet51) |
| Header after PIGIRON including NUL | 02 00 33 00 01 00 00 00 00 00 00 00 |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint | 51 |
| Base work schedule | pigiron-script-work-51 |
| Realm manifest | locked-realm-bootstrap-v22 |
| Consumer invocation checkpoint | 51+consumer-invoke-1 |
| Consumer invocation work schedule | pigiron-script-work-51+consumer-invoke-1 |

Inherit profile 50 grammar, instructions, verifier, digest domains, admission and
100 MiB fixed backing limits.
Select 51 explicitly for native development.
Retain prior Code, grants, manifests, schedules, checkpoint format and selectors.
The typed branch covers the admitted Uint8Array kind, including branded subclasses.
Other typed element kinds, detached, resizable and shared buffers remain outside the
admitted native graph.
Use ordinary admitted source objects, their accessors and their prototype chain.
The method does not introduce Proxy support.

The sole new native reference is bytes `07 11` followed by exactly the 24 UTF-8 bytes
of `TypedArray.prototype.set`, with no terminator or alternate spelling.
The locked intrinsic is the own set property of the shared TypedArray.prototype.
Uint8Array.prototype inherits it and has no own set.
The native function is callable with name set and length 1, has no [[Construct]],
and inherits Function.prototype.
The manifest and runtime expose the same identity through member call, descriptor
and prototype access, extracted call, Function.call/apply/bind and Reflect.apply.
Inherited constructors, derived receivers and an altered receiver prototype do not
change brand dispatch.
The method carries no authority to acquire Code or grants or to change the current
compartment.
Authenticate the owning profile and its exact native identity before dispatch or
point use, including from saved references, bound functions or closures.
There are no new symbols, instructions, point layouts, Value tags or resumable
native states.

## Native qualification

Validate identity, frozen descriptors, aliasing, exact error identity, getter and
conversion ordering and budget stop points by strict guest programs.
Include a real branded receiver with a changed prototype, nonconstructibility
through normal and Reflect construction, and an ordinary lookalike that fails before
offset coercion.
Exercise omitted source and offset, -Infinity, a negative fraction truncating to
zero, a huge finite offset, +Infinity competing with a length hook, exact endpoints,
and empty sources that fit or overrun.
Include nonenumerable inherited indexed values, missing elements, live source
mutation, reentrant writes on the same destination page, and source length changes
after capture.
A scalar BigInt source and a BigInt element take different paths.

Compare warm MemoryStore and SQLite and cold SQLite at the same fuel.
Exercise exact partial-page overlap in both directions, exact and disjoint aliases,
distinct buffers, dense and sparse 100 MiB backing, and zero-source clears.
Trace range-local payload keys, physical staging and decoded byte volume with a
small interval on a large backing and with an enlarged unrelated retained heap.
Observe the byte just outside each end of a destination interval.
Run a fitting source longer than the inherited constructor's initializer retention
bound and confirm that the method does not retain the collection.

Run both tuples through fresh-process SQLite reopen and fresh SQLite typed handoff,
including persisted ordinary, bound and closure references to the exact callable.
Confirm restored alias ranges, retained output identities, reply bytes and replay
fuel with the original grants.
Check rollback on one-short bulk copy and late array-like fuel or resource failure.
Catch a guest abrupt completion after partial progress and check its visible prefix.
Separately publish a delivery with an uncaught guest throw and observe the preceding
effects after reopen.
Inject a store failure and open the committed head before retrying.

Try the new serialized spelling in every applicable earlier profile and reject it.
Try wrong and stale manifests, mismatched schedule, Code and grants, tuple suffix
mismatch and an alternate spelling or compact selector.
Confirm predecessor checkpoints and programs preserve their earlier artifacts, fuel,
results and identities.
Follow the [native logical handoff contract](checkpoint-store.md).
Run the native typed handoff witnesses with `native-sqlite,checkpoint-transfer`
without CLI feature dependencies.

## Test262 evidence plan

Use the pinned Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`.
The [strict case inventory](typed-array-set-test262.tsv) identifies unchanged files
by exact path and SHA-256.
Run originals with their original harness and distinguish a harness failure, absent
constructor family, locked reflection difference, and an actual method failure.
Keep focused Uint8Array witnesses separate from the standard run and report their
status independently.
Tests that require other typed element kinds, resizing, detachment or shared memory
need separate applicability records.
The native `typed-array-set-development` shard ran all 36 strict originals on
profiles 50 and 51. Their complete case records matched.
All stopped in the original `sta.js` with a TypeError before the case body.
The separate profile 51 own-method diagnostic reached a ReferenceError in
`testTypedArray.js` for 33 cases and in `propertyHelper.js` for three.

## Native observations

The [guest checks](../../tests/typed_array_set.rs) use ordinary calls from
authenticated Scripts on MemoryStore and SQLite.
They cover live getter and conversion ordering, partial writes, reentrant
writes to the same page, and unaligned overlapping copies in both directions.
A separate array-like input traversed 1,048,577 indices, including the final byte,
in 5,259,366 credits.
The [native checkpoint checks](../../tests/typed_array_set_checkpoint.rs) compare
replay, stored aliases and saved callable identity after fresh-process reopen
and typed SQLite transfer under both checkpoint tuples.

The full-span SQLite `set` copied 104,857,600 bytes for 1,638,413 credits with
both sparse and fully populated source pages, including 13 credits of Script overhead.
Each run performed 51,200 backing-page point probes.
The sparse destination required two page writes and one deletion.
The dense destination required 25,600 page writes, one per changed page.
The unoptimized native copy took 0.73 s sparse and 1.33 s dense on Darwin arm64
in single observations, excluding setup and verification.

Run the original corpus shard with the native `pigiron-test262` binary and
`--script-profile 51 --shard typed-array-set-development`.

## Browser qualification

Browser selector and IndexedDB behavior remain future work.
Before enrollment qualify the exact successor tuples, same-fuel execution,
checkpoint replay, and cross-target handoff under the browser transport's own
envelope limits.
