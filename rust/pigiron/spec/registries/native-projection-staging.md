---
id: native-projection-staging
kind: registry
target: rust
depends: [native-inventory-bookmarks, native-strong-mark-workspace, native-projection-facts]
affects: [MARK-EPOCH-1, MARK-RETRY-1, MARK-BUDGET-1, RECLAIM-RACE-1]
---

# Native SQLite projection staging for plain format 16

Use an explicitly initialized private scratch database for a single source path, source
lineage identifier and exact committed head.
Reopening checks the scratch identity, version and catalog and requires an exact match on
every binding field, including opaque consumer bytes.
Normalize the source path with the same absolute-path operation as the native store.
The caller owns both paths and keeps them stable, including their lineage, while using the
workspace.
The scratch database uses the staged, no-replace creation protocol of the
[strong mark workspace](native-strong-mark-workspace.md).
It never writes the authoritative store.
Scratch schema version 2 adds async frame slot evidence.
Version 1 workspace files require a rebuild from the start in a newly initialized workspace.
A version 1 bookmark may already have skipped slot evidence.

The persistent scan position is start, a native exclusive inventory bookmark, or complete.
Each advancing transition compares the entire previous position, including the bookmark
bytes when present, and installs a different position in an immediate transaction.
A consumed point inserts one classified fact or coverage blocker keyed by its original
namespace and BLOB key.
A range boundary or exhaustion updates only the position.
The transaction couples the insertion and cursor advance so that a retry cannot skip the
point or append its fact twice.
On an ambiguous transaction outcome, reopen the workspace to establish the durable
position before retrying.
A position read can first obtain its length and then request a bounded materialization.
Each persisted fact contains its original typed key, local role, optional owner and at most
three references.
Recover root names and property key identities from the stored original key.
For an async frame scope or value slot, store the validated payload once and recover
its continuation identity, slot index, kind, and optional typed reference from the
original key and payload.
Index the slot as a blocker even when its payload has no reference.
Variable-width fields come from one admitted point and are charged to its logical budget.
An indexed lookup can report one staged fact by key or the least blocker key.
These diagnostic reads materialize at most one row and do not charge the ingestion meter.

The completion position records scan exhaustion.
It supplies neither verified coverage nor authority for marking, publication or deletion.
