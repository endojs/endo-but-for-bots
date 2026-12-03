---
id: native-reclamation-promise-allocation
kind: registry
target: rust
depends: [heap, store, heap-reclamation]
affects: [RECLAIM-LIVE-1, RECLAIM-DEAD-1, RECLAIM-COMPAT-1]
---

# Format 16 Promise scheduler allocation floor

Plain format 16 uses one persistent scheduler issuer, the `Allocation/script-promise`
point written by `Heap::allocate_promise_identity`.
The value is one fixed-width, eight-byte unsigned big-endian integer and is the last
issued serial.
Missing means the initial floor of zero.
An explicit eight-byte zero has the same allocator interpretation.
Issued serials start at one.
The maximum `u64` value is an exhausted issuer and must remain intact.
The allocator reports exhaustion without wrapping, and reclamation preserves the floor even
if no issued record remains.
An invalid floor width is corruption.
An identical key spelling in another namespace does not name the floor.

| Issuance | Represented format 16 evidence |
| --- | --- |
| Promise value | Value point ID, fulfilled or rejected state values, generic result capability values and callables, reaction handlers, and finally capture values. A callable is a typed alias of its stored Value ID. |
| Resolver gate | Gate point ID and resolver slot gate references. |
| Result capability | Capability point ID, then reaction result and async frame result references. |
| Continuation | Active async root and frame identities, resume reactions, frame slot ownership, and ordinary suspended for-in, spread and literal-owner links. |
| Promise Script association | The typed identity from `Execution/script-job-script/<ScriptId>`. A quiescent checkpoint has no queued jobs to refer to it. The [association graph](native-reclamation-roots.md#format-16-promise-script-associations) checks its Code, home and admission independently. |

`PromiseId` comes from the heap object allocator.
Object and resolver function identities, compartments, job queue cursors, reaction and slot
indices, enumeration and spread builder identities, and primitive numeric guest data do not
establish use of a scheduler-issued serial.
Their encoded words can coincide with issued serials.

Classify a locally decoded floor as a retained record with no guest edges.
Check the floor against all represented scheduler identities in their typed roles, including
claims in otherwise unreached owners and references in locally validated companion records.
Report each point claiming an ID greater than the observed floor as unresolved.
When a present floor is too low, report the floor itself as unresolved and retain it.
A missing floor has no point to report.
Preserve established positive paths when separately reporting unresolved issuance.
This check does not establish completeness, validate global issuance uniqueness, or give
removal authority.

## Native vectors

| Committed fixture or inventory control | Expected observation |
| --- | --- |
| Suspended async function awaits a pending Promise, retains an object, and coexists with an independent orphan Promise. | Keep the floor and pending execution through reopen. The orphan Promise object ID may exceed the scheduler floor through the separate object issuer. |
| Lower or omit the floor in a copied inventory of the same checkpoint. | Each point claiming a greater scheduler ID is unresolved, including claims from unreached resolver gates. A present low floor is retained and unresolved. |
| Replace the floor with a seven-byte word, zero, or maximum `u64`. | Report a seven-byte floor as corruption. Zero with scheduler claims is too low. The maximum is retained and covers all represented IDs. |
| A checkpoint with no Promise activity and no scheduler allocator point. | Absence is ordinary and adds no unresolved records. |
