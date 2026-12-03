# Checkpoint-store registry

This registry defines the first checkpoint-store conformance interface and its exact logical
fixtures. It applies to both the memory model and the SQLite adapter. The
[store contract](../nodes/store.md) defines the durability and snapshot guarantees.
The memory model supplies a simulated persistent image for crash vectors.
The SQLite adapter reopens its database and recovery files.

## Values

- A revision is an opaque, nonempty string scoped to a store lineage. `null` denotes a
  fresh store for comparisons. A publisher chooses a fresh revision for each attempt.
  That revision serves as the unique publication marker in this interface.
- A head contains `revision`, `formatVersion`, `frontier`, and `consumer`.
  The frontier counts the consumed prefix of the consumer's ordered input stream.
  Its fixture encoding is an unsigned decimal string with no leading zeroes except `"0"`.
  Consumer metadata is opaque bytes.
- A point key is a pair `[space,key]`. The fixture spaces are `root`, `heap`, `code`,
  `execution`, and `allocation`. Each space has its own byte-key namespace.
  The fixtures exercise the store below guest record decoding.
  Record values are opaque bytes at the adapter boundary. The caller validates decoded
  values against the applicable record format. Structural damage reported by the adapter
  uses `corrupt`.
- A batch key is the revision that published the batch. Each record has a zero-based
  ordinal, a fixed unsigned 32-bit operation tag and a byte payload. Its logical ID is `[revision,ordinal]` within its lineage.
  Ordinals in a batch are contiguous and listed in increasing order. A revision with no
  outbound records has no retained batch.
- Fixtures encode byte strings as lowercase hexadecimal with two digits per byte and
  no prefix. The empty string encodes zero bytes. Arrays preserve order. JSON object
  member order has no significance. Adapters may choose their physical encoding.
- `S0`, `S1`, and `G` below name handles in the test harness. Adapters may represent
  handles differently. The harness compares status names and specified value fields,
  ignoring extra adapter diagnostics.

## Operations

Operations returning only a status use the string shown in the fixtures. Operations returning
data use an object with a `status` field. Misuse of a closed handle, invalid argument encoding,
or an illegal driver sequence is a caller error outside the vectors.

| Operation | Effect and result |
| --- | --- |
| `open()` | Open the current committed snapshot. Return `fresh`, `unsupported-format`, `corrupt`, `contention`, `storage-error`, or `{status:"open",snapshot,head}`. A snapshot carries the head plus the visibility boundary for point reads and retained batches. |
| `read(snapshot, keys)` | Return `{status:"read",records:[...]}` with one `{status:"found",record}` or `{status:"absent"}` per supplied key, in request order, including duplicates. An empty request returns an empty list. On snapshot loss, corruption, contention, or a storage error return `stale`, `corrupt`, `contention`, or `storage-error` for the call. No partial result is returned. |
| `batch(snapshot,revision)` | Return `{status:"batch",records:[...]}` for a retained batch, or `absent`. Each record is `{id,tag,payload}`. Use the same snapshot-level errors as `read`. |
| `begin(expected)` | Open one private group against the expected head revision. Return `{status:"begun",group}`, `conflict`, `contention`, or `storage-error`. Begin performs no publication. Commit still checks the expected head. |
| `stageGroup(group,changes)` | With no active delivery, stage checkpoint-level changes using the same ordered operations as `stage`. This supports initial roots and other checkpoint metadata records that do not consume input. Return `ok`, `contention`, or `storage-error`. A staging error aborts the group. |
| `beginDelivery(group)` | Open the next delivery from the group's staged state. Return `ok`. Only one delivery can be active in the group. |
| `stage(group,changes,outputs)` | Within the active delivery, apply changes in supplied order using `["put",pointKey,record]` or `["delete",pointKey]`. Deleting an absent key is a no-op. Append the supplied list of tagged syscall records, each `{tag,payload}`. Return `ok`, `contention`, or `storage-error`. A staging error aborts the group and retains the committed head. |
| `readGroup(group,keys)` | Use the `read` result shape, with the group's expected checkpoint updated by all staged changes, including the active delivery. A group rooted at `null` starts with no records. A backend failure invalidates the group. |
| `finishDelivery(group)` | Seal the active delivery at quiescence. Increment the group's completed input count by one. Return `ok`. |
| `discardDelivery(group)` | Restore the active delivery's entry state, including the output list. Preserve earlier sealed deliveries and leave the completed input count unchanged. Return `ok`. A backend failure returns `storage-error` and aborts the group. |
| `discard(group)` | Close the group and discard its complete delta and outputs. Return `ok` or `storage-error` if private cleanup fails. A cleanup failure never authorizes publication. |
| `commit(group,next,retire)` | With no active delivery, compare the group's expected revision and publish the sealed state, outputs, new head metadata and any authorized retirements atomically. `next` contains the proposed revision, format version and consumer bytes. The adapter computes the frontier from the expected frontier plus sealed deliveries, using zero for a fresh store. `retire` lists older batch revisions whose disposition or transfer the consumer has durably recorded or is recording in `next.consumer`. Return `{status:"committed",checkpoint}` with its revision and format version, or `conflict`, `contention`, `failed`, or `indeterminate`. Every commit result closes the group. |
| `reconcile(expected,attempt)` | Use a fresh authoritative read once the original attempt can no longer publish. Return `{status:"committed",checkpoint}` if the head matches `attempt`. Return `unpublished` if the head still matches `expected`, including fresh storage. Otherwise return `unresolved`. A read failure or a potentially active original attempt also yields `unresolved`. |
| `close(snapshot)` | Release the snapshot. It never commits changes. Return `ok`. |

The store driver invokes `discardDelivery` for fuel exhaustion before retrying that input with
a fresh budget. If rollback encounters an ordinary storage failure, the driver's retry starts
from the committed frontier after discarding the group. The store driver establishes publication
settlement before attempting the authoritative read in `reconcile`. A crash drops live groups and their handles. Reopening reads the durable
frontier. The caller supplies pending inputs from that frontier.

Use `conflict`, `contention`, or `failed` from commit only when the attempt is known to
have published nothing. An unproven outcome is `indeterminate`. An adapter may report
`stale` on subsequent access through an old committed snapshot. Each successful access
through that snapshot still uses its original visibility boundary. There is no requirement
to enumerate all point records to run any operation.

The VM can detect corrupt code or heap records even when the adapter has returned
the requested bytes successfully. In that case it invalidates the unpublished group
before returning the error, including any earlier sealed deliveries in that group.
Invalidation is idempotent and releases the writer. Explicitly discarding the failed handle
succeeds after this cleanup, even if a new writer is already active. Exercise this with a valid-sized
artifact under the wrong digest after sealing an outbound call. Open another writer
against the original head while the failed handle is still in scope, then replay.
The previous call, staged record replacement and frontier advance must all be absent.

## Golden transaction and retry

Start with a fresh lineage. The harness stages two ordered inputs. It models fuel
exhaustion of the second input after staging payload `"bb"`, discards that delivery,
then retries the same input successfully with payload `"cc"`. The store receives
staging and rollback calls from the driver. Fuel amounts are specified by the execution
profile.
In each line the left side is the operation and the right side is the expected result. JSON in arguments and results uses the encodings above.

```text
open() => "fresh"
begin(null) => {"status":"begun","group":"G"}
stageGroup(G,[["put",["allocation","00"],"00"]]) => "ok"
commit(G,{"revision":"r0","formatVersion":"1","consumer":""},[]) => {"status":"committed","checkpoint":{"revision":"r0","formatVersion":"1"}}
open() => {"status":"open","snapshot":"S0","head":{"revision":"r0","formatVersion":"1","frontier":"0","consumer":""}}
begin("r0") => {"status":"begun","group":"G"}
beginDelivery(G) => "ok"
stage(G,[["put",["root","61"],"01"],["put",["heap","61"],"10"]],[{"tag":7,"payload":"aa"}]) => "ok"
finishDelivery(G) => "ok"
beginDelivery(G) => "ok"
stage(G,[["delete",["root","61"]],["put",["heap","61"],"20"]],[{"tag":8,"payload":"bb"}]) => "ok"
readGroup(G,[["heap","61"],["root","61"]]) => {"status":"read","records":[{"status":"found","record":"20"},{"status":"absent"}]}
discardDelivery(G) => "ok"
readGroup(G,[["heap","61"],["root","61"]]) => {"status":"read","records":[{"status":"found","record":"10"},{"status":"found","record":"01"}]}
beginDelivery(G) => "ok"
stage(G,[["put",["heap","61"],"30"]],[{"tag":8,"payload":"cc"}]) => "ok"
finishDelivery(G) => "ok"
read(S0,[["root","61"],["heap","61"]]) => {"status":"read","records":[{"status":"absent"},{"status":"absent"}]}
batch(S0,"r1") => "absent"
close(S0) => "ok"
commit(G,{"revision":"r1","formatVersion":"1","consumer":"ef"},[]) => {"status":"committed","checkpoint":{"revision":"r1","formatVersion":"1"}}
open() => {"status":"open","snapshot":"S1","head":{"revision":"r1","formatVersion":"1","frontier":"2","consumer":"ef"}}
read(S1,[["heap","61"],["heap","62"],["root","61"],["heap","61"]]) => {"status":"read","records":[{"status":"found","record":"30"},{"status":"absent"},{"status":"found","record":"01"},{"status":"found","record":"30"}]}
batch(S1,"r1") => {"status":"batch","records":[{"id":["r1",0],"tag":7,"payload":"aa"},{"id":["r1",1],"tag":8,"payload":"cc"}]}
close(S1) => "ok"
begin("r0") => "conflict"
```

For the retention extension, publish a zero-delivery revision `r2` from `r1` with
format version `"1"`, consumer bytes `"ef"` and an empty retire list. Reopen. Its
frontier is `"2"`, `batch(snapshot,"r1")` returns the same two records, and
`batch(snapshot,"r2")` returns `"absent"`. Then publish `r3` from `r2` with consumer
bytes `"01"` recording disposition and retire list `["r1"]`. Reopen. The head is
`{"revision":"r3","formatVersion":"1","frontier":"2","consumer":"01"}` and
`batch(snapshot,"r1")` returns `"absent"`. The point read from `S1` has the same
result on the new snapshot.

## Golden publication faults

Fork each vector from the first fixture immediately before the `commit` proposing `r1`.
Close the old read snapshot, as in that fixture. The fault mechanism is adapter-specific.
For a staging fault, fork before the first call to `stage` and inject a write error after
its first physical write or at the equivalent fault boundary in the memory model. The call
returns `"storage-error"`, invalidates `G`, and leaves revision `r0`, frontier `"0"`,
both touched point keys absent, and batch `r1` absent.
After a simulated crash, reopen before examining retained state.

| Fault or crash cut | Publication result if the process returns | Reconciliation and committed observation |
| --- | --- | --- |
| Explicit group discard | `discard(G)` returns `"ok"` | Revision `r0`, frontier `"0"`, both point keys absent, batch `r1` absent. |
| Contention known to prevent publication | `"contention"` | `reconcile("r0","r1")` returns `"unpublished"`. Same committed observation as group discard. |
| Storage failure with known rollback | `"failed"` | `reconcile("r0","r1")` returns `"unpublished"`. Same committed observation as group discard. |
| Crash before publication | No response | `reconcile("r0","r1")` returns `"unpublished"`. Same committed observation as group discard. |
| Crash after durable publication or loss of the success acknowledgement | No response on crash, otherwise `"indeterminate"` | `reconcile("r0","r1")` returns `{"status":"committed","checkpoint":{"revision":"r1","formatVersion":"1"}}`. Checks on the fresh snapshot match `S1` exactly. |
| Timeout while the submitted attempt can still publish | `"indeterminate"` | `reconcile("r0","r1")` returns `"unresolved"` even when a reader sees `r0`. The driver waits before retry or dispatch. Once the attempt settles, expect the matching publication or rollback result above. |
| Storage inaccessible during reconciliation | `"indeterminate"` for the original publication | `reconcile("r0","r1")` returns `"unresolved"`. Retry and dispatch of the attempted batch wait for an authoritative result. |

There is no durable delivery receipt table. The frontier and retained batches are sufficient
for these crash and replay vectors.

## Bounded structural point reads

When the VM knows a record's largest legal encoded length, it can request one point with
that byte bound. The adapter checks the actual length before copying a value into VM memory.
An absent point returns absence. An oversized present point reports corrupt storage and
invalidates the attempted group. It never returns a partial value.
The bound is inclusive, including zero for a point that may hold an empty value.
Read from the current private overlay, or from the group's expected revision on a miss,
so the length and returned bytes always refer to the same value.
The VM uses this operation when restoring captured code, Promise records and suspended frames.

## Native logical handoff

A Rust embedding can opt into typed logical checkpoint transfer with
`checkpoint-transfer` and select SQLite with `native-sqlite`.
With this pair the library exposes its SQLite export and import methods directly.
The embedding can pass the exported image to a fresh destination without linking
the browser or conformance CLI and without serializing it as JSON.
The [logical transfer contract](browser-checkpoint.md) governs validation,
publication order and the consumer's authority over handoff.
The JSON interface remains available to existing browser CLI callers.
