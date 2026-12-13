---
affects:
  - IH-NATIVE-CHECKPOINT-1
  - IH-RECOVERY-ARRAYS-1
---

# Array encoding during an incremental checkpoint

For [IH-RECOVERY-ARRAYS-1](../nodes/worker-checkpoint-recovery.md) and
[IH-NATIVE-CHECKPOINT-1](../nodes/native-checkpoint-primitives.md), preserve the
ordinary store's canonical Array payload, section digest and update selection.
A clean Array section must require no Array extraction or encoding.
A dirty section may require an ordered list of owners and the encoded bytes.
Avoid copying the items of each Array into a second collection to produce those bytes.
When the validated incremental batch already contains encoded updates,
the SQLite adapter must submit those buffers without cloning the update list
or its payloads first.
The store still validates the supplied canonical bytes before applying them.
Keep the existing heap format and publication boundary.

## Comparison

Compare the submitted bytes for a changed Array section to an independently
materialized full snapshot of the same live state.
Include sparse indices, a length change, empty Arrays and a retained large Array
beside a small edited one.
Include a mixture of ordinary Arrays and Arguments.
Preserve owner and index order, item attributes, holes and the omission of the
pristine Array prototype.
A dirty candidate identical to the committed payload still skips the update.

Exercise an unsuccessful publication, check that the previous heap remains
recoverable, retry and verify the edited values after reopening.
Check the [peer and replay scenarios](worker-device-write-vectors.md#outbound-batches-and-saved-arrays)
for identical output frames, metering and guest contents.
Separate the cost of copying live items from encoding, SQLite row submission
and physical disk traffic.
Measure item counts and temporary storage on a large fixture.
Do not infer fewer disk writes from avoiding the intermediate copy.
