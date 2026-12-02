---
id: script-map-profile
kind: registry
target: rust
depends: [script-iterator-profile, script-map-iteration, map-order-records, intrinsic-manifest-v3, store, fuel]
affects: [LANG-PROFILE-1, AOT-VERIFY-1, AOT-RESTART-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, HEAP-RECORDS-1, BROWSER-PARITY-1]
---

# Indexed Map development profile

| Script profile | Artifact ABI | Required features | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- |
| Indexed Map (7) | 7 | 127 | 7 | `pigiron-script-work-7` | `locked-realm-bootstrap-v3` |

Profile 7 adds feature bit 6 to the six required by profile 6.
It inherits the profile 6 Script admission rules, opcode table, verifier, artifact framing
and continuation layout, including the strict synchronous for-of operations.
Map traversal uses native calls and requires no new instructions or source syntax.
The Map constructor keeps the preceding profile's admitted initializer surface.
Canonical object and symbol references use the same name encoding, with admission and lookup
through the enclosing profile's manifest.
The [v3 manifest refinement](../nodes/intrinsic-manifest-v3.md) specifies the new
canonical names and shapes.
The [indexed Map records](map-order-records.md) specify the format 7 changes to Map entries,
wrappers and iterators.
Array Iterator and other existing heap records keep their encodings.
Existing continuation and heap Value fields use v3 name admission under format 7.

Select format 7 explicitly for a fresh group at an administrative safe point.
The format selects the exact artifact profile, compiler admission, verifier rules, canonical
reference admission, runtime descriptors, continuation decoding and work schedule.
A checkpoint history has one format, including when transferred among memory, SQLite and
browser stores.
Logical transfer and reopen require verified artifacts with exactly the checkpoint's profile
and the identities recorded in its keys and grants.
A mismatch fails through the existing artifact or storage channel before dependent guest work.
Existing checkpoint histories keep their format, with format 6 still selecting profile 6
and the v2 manifest.
The Indexed Map extension leaves the work schedule and Map records of profiles through 6
as specified by their existing contracts.
A v7 identity or record cannot enter an earlier profile by relabeling, and opening a legacy
checkpoint does not migrate or rebuild its Map index.

## Work schedule

Schedule 7 inherits schedule 6 for existing operations, including Map construction and point
operations.
The v3 global recipes have the same descriptor count as v2.
Existing instruction, native entry, call depth and callback call rules apply.
The following additional debits are in logical execution order.

| Phase | Additional work |
| --- | --- |
| Map iterator factory | One credit before checking the receiver brand, then one before allocating the iterator and its initial cursor. |
| Map Iterator next | One credit before checking the receiver brand, covering cursor inspection and the eventual update or completion. Pay this debit for an already-completed iterator too. |
| Map forEach entry | One credit before checking the receiver brand, then check callback callability even on an empty Map. |
| Map forEach selection | One credit before each successor attempt, including the final attempt that finds no live successor. |
| Selected live entry | One credit after the ordinal is selected and before reading its order record. |
| Selected key or value | For each selected String key or value processed, one credit per started group of 64 UTF-16 code units. Debit before processing that field, after reading and checking its bounded record framing. Values iteration processes the key for the point lookup and the value for the result. Keys iteration processes only the key. Returning an object identity requires no body debit or body read. |
| Map next results and pairs | One per fresh ordinary result or pair array before allocation, and one before writing each of its two own data properties. An entries step creates its pair before its result. |
| Map forEach callback | One credit before dispatching each invocation, in addition to the ordinary call and callback execution charges. Select the current value and key and record the continuation position before dispatch. |
| Map clear | One credit before checking the receiver brand, then a single debit equal to the current live size before staging any change. Size and the bulk debit are unsigned 64-bit quantities. |

For fixed-size entries, starting just after native entry, iterator creation takes two credits,
a successful keys or values next takes five, a successful entries next takes eight, and a next
finding exhaustion or already completed takes four.
The number of deleted positions, number of masks read, clear history and cache state do
not contribute guest work.
Storage polling resumes at the pending operation with prior debits, cursor progress and guest
effects intact.
A delivery failure discards these provisional changes and keeps earlier quiescent deliveries
in the same group.

## Admission evidence

- Reopen the unchanged profile 6 artifact and checkpoint fixtures in fresh processes.
  Verify v2 Map descriptors, format 6 point keys, original budget boundaries and both
  million-entry cold hit and miss traces.
  Reject profile 7 artifacts and v3-only names under format 6 and reject profile 6 artifacts
  under format 7.
- Exercise v3 descriptors and canonical aliases through guest execution and through the
  independent manifest contract checks.
  Verify native dispatch, inherited iterator identity, constructor/tag behavior,
  own-key descriptor order and brand checks.
- Run the independent [Map traversal](script-map-iteration.md) and
  [record integration](map-order-records.md) vectors for admitted format 7.
  Include exact-budget and one-below runs around selection, result and pair writes, callback
  dispatch and clear.
  Check adapter reads separately from execution fuel, including after a storage wait.
- Compare native and browser results, fuel and publication boundaries, including logical
  transfer and restart with both active and exhausted aliased iterators.
  Record the applicable integration and generated-unit evidence before enabling profile admission.
