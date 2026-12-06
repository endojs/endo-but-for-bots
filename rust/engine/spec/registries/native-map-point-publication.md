---
id: native-map-point-publication
kind: registry
target: rust
depends: [native-durable-map, native-publication]
affects: [IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-FORMAT-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-ACC-PROFILE-1, IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1]
---

# M4P2 point publication experiment

Exercise the [Number edit contract](../decisions/native-map-mutation.md) and
[its independent model](native-map-overlay-harness.md) through the same consumer
as [indexed publication](native-indexed-publication-vectors.md).
This disposable profile starts at `c8a3c7479`.
At that revision only the isolated model can represent deletion gaps and generation changes.
No API can atomically publish its deltas through either backend.

## Admission and format

Use `Program::compile_mutable(scripts, tag, initializer)`,
`MemoryStore::new_mutable_publication()` and SQLite
`create_mutable_publication(path, profile)` or `open_mutable_publication(path, profile)`.
Keep the existing consumer's create_indexed, resume_indexed, delivery and publication API.
Bind `IH-M4P-2/<profile hex>`, application ID `M4P2`, schema 38 and the M4P1 geometry.
Use fresh histories and preserve existing readers.
Reject mixed store, profile, format and meter identities before mutation.
Run the same strict precompiled initializer on both backends.
Select the sole nonempty strong Map, assign it a fixed namespace and generation zero,
and index its entries in insertion order starting at ordinal zero.
Reject zero or several candidates, a retained iterator over the selected Map,
an unsupported key or value, any emit or an initialization throw.
Normalize the checkpoint's Map data before exposing the new history.
Consume the offline initializer at bootstrap and expose a session only after indexed attach.
Reject an API that would return the initializer as a live session before writing the seed.
Bind the selected owner independently of the mutable header and check the binding on reopen.
An ordinary property enumerator can retain the wrapper without reading its Map entries.
After a lost reply refresh the attachment from the reconciled head, even if the first
attempt to read it failed.
Every reopen, replay and reattachment must give the same native wrapper its indexed state.
A selected Map may later be empty.
Keep ordinary unselected Maps on their existing implementation.

## Scope and limits

Admit Number keys and fixed-width primitive values undefined, null, Boolean and Number.
Require native size, get, has, set, delete and clear through aliases and promise jobs.
Preserve the model's exact branch prices with the ordinary call and opcode work.
Require a settled check before effect. No debit depends on physical layout or cache state.
Implicit and explicit iteration, callback traversal, upsert, reference keys or values,
portable export and collection of the indexed representation await their own contracts.
Refuse unsupported operations before exposing a partial or empty representation.
A delivery-level refusal restores the staged prefix even when caught by guest code.
Keep storage faults operational and never expose them as absence.
There are no reference edges in the separate primitive records.
Keep existing wrapper, ordinary property and alias edges.
Require a distinct extension with exact tracing before any indexed guest references
or maintenance can be enabled.

Use the model's fixed group limits across all staged inputs, with a 4,096-attempt
counter, 4 MiB logical private reservations, 2,048 row actions, 96 KiB Map deltas,
1,004,096 live entries and 4,194,304 retained 65-byte rows.
These are the model's existing stress envelopes. The byte and row history limits coincide.
Keep the consumer's 64 KiB transaction cursor and other M4P1 limits separate.
For admission reserve one private allowance and one full delta export per reconstruction,
plus 512 bytes for each possible selected point read on replay.
Use the greater of the dispatch count and the gross raw charge divided by 16,384,
rounded up. Every successful point read charges at least 16,384 raw units.
This also covers native loops that issue several point calls within a single dispatch.
Use gross work before refunds. This conservative host reserve does not change guest fuel.
Track physical work independently. Existing arena limits bound heap geometry.
Use the full writer, page and WAL checks in the [mutation vectors](native-map-mutation-vectors.md)
before treating a run as physically qualified.

A live group reads its staged keys first. A base point reads at most one selected row.
Omit predecessor and successor queries in this profile. No ordered cursor is admitted.
Write only changed headers, physical point deletions, replacements and surviving appends.
An effective clear advances generation and retains old rows without reading them.
Never recycle an ordinal. A quiet read and an empty clear cause zero Map row writes.
Check base epoch, owner, expected header, totals and format at the verified writer.
Publish final Map changes, heap, ordered input and receipt digest, frontier, outbox
and consumer data together under the existing expected-head transaction.
Retain the accepted prefix across a failed delivery.
An explicit abort or confirmed publication failure discards the whole group under
IH-PUB-ATOMIC-1. An uncertain submission blocks progress pending reconciliation.
Rebase after a successful publication before the next delivery.
Use the selected proof and occurrence checks of M3.

## Required observations

Seed global m with entries (1,11), (2,22), (3,33) and an alias.
In A replace 2 with 42, delete 1, append 4 with 44 and emit [3,42,44].
B clears, reinserts 1 with 71, emits [1,71] and executes a finite costly suffix.
Exhaust B after emission, then inspect or retry B alone.
Require the same receipts and ordered effects as a funded arm, and exactly one accepted
A and B. Verify the original durable head before publish and the new one after reopen.
Check separately a published A, insert after deletion, clear without inserts,
an empty clear and a pure read. Inspect persisted ordinals, generation and retained counts.
Test signed zero, distinct NaNs, present undefined, non-numeric rejection and B-only retry.
Repeat the mixed group under explicit abort, lost reply, writer failure and writer death.
At 1,024 and one million entries compare the same guest operations in a fresh process.
Keep scale, fault admission, proof, physical accounting and independent pricing verdicts
separate. An unobserved case remains open.

## Writer envelope

For a post-bootstrap transaction cap the changed heap records at 2,048, dirty slot
pages at 128, changed chunk extents at 128, heap and state payload at 8 MiB and
consumer metadata including effects at 4 MiB before commit.
Count effect payloads plus eight bytes per tag and length and the exact cursor bytes.
Refuse an oversized output extension before staging and restore the preceding prefix.
If only the chosen cursor would exceed the combined bound, reject before submission
and let the consumer retry with a smaller cursor.
The fixture changes a handful of slots and emits single-digit payloads.
These deliberately loose safety margins exercise separate refusal paths and leave room
for metadata and page amplification. They are experimental and specific to this profile.
Check them independently of the Map limits and record what the byte totals cover.
The offline million-row seed is separate from this envelope.
