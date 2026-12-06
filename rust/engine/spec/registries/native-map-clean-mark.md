---
id: native-map-clean-mark
kind: registry
target: rust
depends: [native-durable-map, native-publication]
affects: [IH-MAP-TRACE-1]
---

# Exact marks on a committed M4R1 Map

Observe the marks in a disposable build after normal publication, before any sweep.
Use the VM's existing strong marking worklist, roots, side-table edges and ephemeron
fixpoint. Compare an ordinary resident VM, the reference memory store and SQLite.
Each uses its own slot identities. Compare labeled objects across arms.
The [M4T1 control](../../targets/native/evidence/m4/README.md#exact-collection-on-a-reopened-m4t1-map)
provides separate evidence on the earlier format.

## Two histories with one indexed owner each

Seed one Map M with object entry Gk → Gv. Clear M and publish entries K → O,
1 → A, 2 → A and Dk → Dv. Replace O with V and delete Dk in a second publication.
K and T reference each other. O and V have the same properties, including a self
reference. Preserve a weak reference to each of the ten labeled objects through
ten ordinary globals. End each setup input with a scalar and drain its jobs.
In one history keep the ordinary global pointing to M. In the other drop that global
in a separate input. Publish and close both histories, including the control with
the equivalent final scalar input. The admitted format has one indexed Map owner.

| History | Marked target objects | Unmarked target objects | Current Map rows visited |
| --- | --- | --- | ---: |
| Rooted M | M, K, T, V, A | Gk, Gv, O, Dk, Dv | 3 |
| Dropped M | None | M, K, T, V, A, Gk, Gv, O, Dk, Dv | 0 |

All ten weak wrappers must be marked in both histories.
The two primitive-key rows must reference the same A.
Resolve the labels on an independent copy using the globals, weak-reference records
and committed key and value locators. Check the predecessor containing O and the deleted
row before advancing it. Verify that the physical Gk → Gv row still exists in the
retired generation at observation time. Keep the labeled roster out of the marking pass.

## Observation boundary

Use an exclusively attached, clean, quiescent M4R1 session with the correct committed
head and no staged delivery. Use fresh attachments and repeat after cold reopen.
For each reached indexed owner, enumerate its current rows in ordinal order using the
existing checked successor lookup. Check monotonic progress, current scope, and equality
between the row count and the committed header. Visit object references in both columns.
Keep the directory out of the root set. A missing row or operational failure must
discard the observation without producing a partial mark report.

Measure logical rows, edges and selected store reads separately.
Capture newly marked slot identities during traversal. A full scan of slot bodies to
construct the report would change the observed storage work.
Check the observed head, frontier, ordered effects, guest fuel and durable heap before
and after the observation. A mark-only pass spends no guest fuel, publishes no changes,
and never clears weak targets or invokes guest code. Discard the scratch session.
Keep normal maintenance admission and historical compatibility unchanged.

Check that an omitted key visit loses K and T, an omitted value visit loses V and A,
a retired-generation scan adds Gk and Gv, and a directory-root scan visits the dropped
Map. Substituting O for V must fail even though the count and object shape agree.
An operational read failure must produce an error. Use a fresh untouched seed to retry.
The [full reachability vectors](native-map-vectors.md#f1--reachability-and-format)
also require cursor, ephemeron and slot-reuse cases. Durable reclamation requires its
own atomic publication evidence.
