---
id: native-collection-trial
kind: registry
target: rust
depends: [native-collection-publication, native-map-reference-publication]
affects: [IH-MAP-TRACE-1, IH-DLV-QUIESCENCE-1, IH-DLV-STAGE-1, IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1]
---

# Native logical collection trial M6G1

Use fresh histories under signature domain `IH-M6G-1` for the first executable
[collection and publication contract](native-collection-publication.md).
Ordinary scripts inherit the M4R1 edit and lookup prices.
The publication input digest prefixes each script name with tag 0, and uses standalone
tags 1 and 2 for collection and notification. The tags each occupy one byte.

Collection starts at a clean committed boundary. It charges one whole fuel unit at entry,
one for each first-marked slot, including newly reachable ephemeron values, and one for
each current indexed row of a marked owner. Charge the visible row count together before
reading that owner's rows. Charge each newly marked slot before expanding it.
A failed charge reports the attempted cumulative cost and the last settled raw charge
in the ordinary delivery fuel format. The failed input consumes no ordinal.
Only after marking completes can the machine sweep and compact resident chunks.
Notification uses the ordinary delivery meter for the scheduled guest callbacks and jobs.
The consumer may group further inputs with a successful collection before publishing.

For this trial, bound the geometry at collection entry to 65,536 allocated arena slots
(including free positions), 4,096 current indexed rows and 4 MiB of chunk arena.
These fixture limits allow the boot heap, small indexed populations and a chunk relocation
test while keeping complete arena walks and weak-key fixpoint passes practical to repeat.
They are experimental operating limits. A release profile needs measurements on larger heaps.
Reserve host reconstruction work for the admitted geometry before collecting.
Disk layout, retired row counts and cache warmth contribute no guest fuel.
Keep retired physical rows in the first trial and preserve the namespace across slot reuse.
