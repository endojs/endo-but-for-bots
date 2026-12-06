---
id: native-aot-group-crash
kind: registry
target: rust
depends: [native-aot-staged-resume, native-publication]
affects: [IH-AOT-RESTORE-1, IH-RSM-FRAME-1, IH-RSM-JOBS-1]
---

# Local process exit during publication of the two-input group

Use a fresh native SQLite history and commit the seed.
Execute the prefix and the Promise settlement as one unpublished group.
Exercise both completion branches and exit the writer at each of the SQLite test hooks.
The earlier hook runs after the transaction writes and before COMMIT.
The later hook runs after COMMIT and before the caller receives the outcome.

Open the database in a separate process. At the earlier hook the seed, its proof and its
one output batch must still be authoritative. Re-execute both inputs and publish them.
At the later hook the reader must find frontier 3, the verified suspended finally frame
and exactly one additional batch with A's and B's ordered outputs.
Resume directly with the finish input.
In both paths run the remaining guest inputs, compare their receipts and effects with an
uninterrupted grouped history, and reopen the final checkpoint.
The [consumer handoff](../decisions/native-pin-recovery.md) governs the local observations.
