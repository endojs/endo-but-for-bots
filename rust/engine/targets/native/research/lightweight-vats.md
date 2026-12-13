# Nearly zero private storage for sleeping vats

The measured unlabeled durable vats had no allocation key and used zero private regular-file
bytes before their first wake.
An explicit label or allocation key can create private metadata before a vat has a heap.
[Daemon registration](../../../../../packages/thixotrope/src/core/daemon.js)
Aim for zero additional private heap payload after a boot-only wake and sleep, then make a
useful vat pay for the state it adds.
Its identity and host routing records still cost space.
Start by testing whether the daemon can recognize and discard a reproducible initialization.
A shared pre-init heap could then reduce the work of waking that vat.
An offline experiment reconstructed the revocable forwarder's closed SQLite file and reopened
one reconstructed revoked checkpoint after orderly daemon shutdown.
[Offline delta measurements](vat-delta.md)

## Where the bytes go

| State at rest | Private SQLite file | Other durable costs in the daemon experiment |
| --- | ---: | --- |
| Registered, never woken (unlabeled, durable, no allocation key) | 0 B | 282 B added to the shared hub per unlabeled session |
| Initialized, zero OCapN frames | 12,550,144 or 12,611,584 B | 174 B private metadata, no journal |
| Forwarder after installation (matched 12,550,144 B baseline) | 13,606,912 B | 174 B private metadata, 11 B journal, 1,578 B growth in the whole case's hub |

The daemon already shares 13,739,359 bytes of pinned executable and boot bundles across vats.
Native JavaScript operations come from the executable.
Each vat persists its own realm, including intrinsic objects and properties changed by lockdown,
retained JavaScript functions and allocator state.
In the direct worker, a bare VM checkpoint took 86,016 B, loading SES and the host bridge raised
it to 4,362,240 B, and loading the peer dispatcher brought it to 7,524,352 B before init.
In one initialized heap, 6,427,181 of 6,688,517 chunk bytes and 2,838,860 of 3,473,180
slot-record bytes were reusable, even though SQLite reported zero freelist pages.
In the first run, installing the forwarder added five occupied SQLite pages (20,480 B) and
4,451 net encoded BLOB bytes to its own pristine baseline.
The destination BLOBs in changed or added rows totaled 7,858,084 B on install in that run
and 8,099,264 B in a second run, which also added five occupied pages.
Both runs measured 1,464,371 B in changed or added rows from the forwarded to the revoked
checkpoint, even though the file size stayed flat.
A reconstructable patch needs the contents and locations of the differences.
The provider's separate heap recorded one successful call.
The client rejected further calls after revocation, sleep and daemon restart.
The hub retained the routing and publication records.
[Daemon measurements](vat-footprint.md) · [Worker breakdown](empty-heap.md) ·
[Runtime pinning](../../../../../packages/thixotrope/src/ironhorse/ironhorse-runtime.js)

## Three stages to measure

1. **Defer the first publication for a provably pristine vat.**
   The existing transport runs init when there is no published heap, then replays the journal.
   Try closing the disposable worker if its entire history consists of trusted boot and the
   exact recorded init, with no guest work, emitted effects, runnable jobs or accepted input.
   Check under the transport's serialized operation queue, with no previous heap or pending
   publication, zero cut and watermarks, and durable identity and compatible replay inputs.
   Preserve failure and retry records.
   A missing file for a *published* vat stays an error.
   Each later cold wake pays for boot and init again.
   Even `evaluate('undefined')` used two inbound and four outbound frames in the real daemon.
   [Transport wake and sleep](../../../../../packages/thixotrope/src/core/durable-worker-transport.js) ·
   [Boot and close policy](../../../spec/nodes/checkpoint-policy.md)

2. **Share an immutable checkpoint just before init.**
   This boundary includes lockdown and the loaded peer dispatcher (7,524,352 B once).
   Init constructs a fresh Compartment, shell and session with pipe identities derived from the
   worker ID and role.
   Both independently built seeds reproduced the fresh worker's VM payload, allocator order,
   edges and meter for each of five IDs after normal init.
   All ten runs emitted zero frames.
   The manifest epoch, commit token and corresponding edge-index epoch differed.
   Those trials cover one build and fixed inputs.
   A reproducible recipe also needs an init with no unrecorded time, entropy or external effects,
   and a seed free of per-vat capabilities.
   The trial copied the seed and materialized a 13,582,336-byte file per result.
   To save private bytes at rest, retain a recipe that names the verified seed, compatible
   runtime and store versions, exact init envelope (including label), and applicable limits.
   Reconstruct in an isolated incarnation.
   Keep the per-vat publication token independent of the seed and its digest.
   Sharing another vat's post-init graph would copy its identity.
   [Seed trials](empty-heap.md#replaying-init-from-a-pre-init-checkpoint) ·
   [Peer construction](../../../../../packages/thixotrope/src/core/worker-peer.js) ·
   [Pipe identity](../../../../../packages/thixotrope/src/net/pipe-network.js)

3. **Measure a private delta against that vat's reconstructed post-init state.**
   After installing the forwarder, recovery must restore its provider presence, client and
   revoker identities, closure flag, peer tables and any outstanding promise state.
   Test storing changes and removals relative to the pinned base, including allocator geometry
   and free-list order, versioned sections, metering and reference indexes.
   With a captured same-vat base, XZ-compressed 512 B block deltas needed 548,318–550,598 B
   for install and 552,978–555,386 B for the revoked state.
   Keeping the compressed base privately alongside its delta cost more than a standalone
   compressed checkpoint.
   Using one independently initialized vat as a shared reference for both runs needed
   870,210–871,702 B for install and 873,938–874,478 B for the revoked state, plus one
   3,846,774 B shared reference.
   Recreating the exact same-vat base from its init inputs remains unmeasured.
   [Offline delta measurements](vat-delta.md#one-reference-across-both-runs)
   Price the index, checksums and private publication record in each candidate.
   Keeping the journal and replaying a short prefix offers another baseline at the cost of
   re-executing guest code and reproducing effects on each wake.
   A full checkpoint remains an option when a delta costs more to restore or store.
   [Store layout](../../../ironhorse-snapshot/src/store.rs) · [Forwarder experiment](vat-footprint.md#no-op-evaluation-and-revocable-attenuator)

Reclaiming SQLite freelist pages could shrink the forwarder's file by up to 253 pages.
The pristine controls had zero freelist pages.
Compression or a sparse encoding of reusable arena interiors could reduce ordinary private
checkpoints.
Verify deterministic reuse, observable bytes, metering and snapshot compatibility before
omitting old contents.
Measure CPU, read amplification and actual allocated blocks.
A smaller standalone heap still repeats the default state for every vat.

## Recovery and the next experiment

The checkpoint branch records the measurements.
Changes to sleep policy, storage format and recovery requirements belong in a separate follow-up
after testing the candidates.
Try the first stage with matched daemon runs at 1, 10 and 100 vat IDs and repeat across process
restarts.
Record the slope of private regular-file bytes and allocated blocks after sleep, shared bytes
once per profile, and host metadata, journal and hub growth separately.
Count temporary main and WAL bytes during wake.
Measure cold and warm time to first reply, CPU and peak worker RSS for fresh boot, seed plus
init and an ordinary restored checkpoint.
Storage sharing alone establishes no reduction in the memory of an awake worker.

Use the same first input in each run and compare meter, guest result and ordered frame bytes,
source identity and sequence numbers *before* hub duplicate suppression.
Reject a seed or recipe that fails those checks or leaks state between vats.
In a follow-up, reconstruct and reopen the installed checkpoint before forwarding the first
call, then reject an out-of-range call, revoke, sleep and restart.
The revoked client must still reject and the provider's call count must remain one.

Exercise the transition from recipe to private heap and subsequent delta publication under the
current single-writer lease.
Make the immutable base durable and verify it before exposing any reference.
Close and sync the first private heap, install its name and sync the parent directory before
publishing its record.
For updates, retain predecessor and proposed records, with the base, private reference, per-vat
token, input cut, outbound base and hub delivery watermark bound together.
Finish covered outputs before selecting the cut.
Trim only after durable publication.
Interrupt before and after each publication and trim, then interrupt recovery again.
After fencing the prior writer and syncing the recovered WAL and directory, a predecessor token
selects the old cut plus replay.
A proposed token selects the new cut.
Any other token or incompatible recipe stops recovery with the journal intact.
A missing base or delta must never resurrect a revoked capability.
Retain referenced bases across upgrades until all dependent records can reopen or have migrated.
An older runtime needs a verified complete checkpoint or must refuse the new representation.
[Crash and rollback decisions](../../../spec/decisions/worker-crash-consistency.md) ·
[Publication order](../../../spec/decisions/worker-publication.md) ·
[SpecGraph recovery trace](../../../spec/README.md#trace-the-crash-recovery-path)
