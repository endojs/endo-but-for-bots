---
id: native-strong-mark-workspace
kind: registry
target: rust
depends: [strong-mark, native-reclamation-roots]
affects: [MARK-EPOCH-1, MARK-RETRY-1, MARK-BUDGET-1, RECLAIM-RACE-1]
---

# Native SQLite scratch space for strong marking

Initialize the scratch database explicitly at a new path.
Build a complete database in a private sibling directory, close it, and hard-link
it at the destination using an atomic operation that refuses to replace an existing file.
This requires a local filesystem that supports hard links.
On Unix, sync the destination directory before reporting successful initialization.
Process death before installation can leave a private sibling directory.
It does not prevent initialization at the intended path.
An existing destination is rejected without modifying it.
The scratch database has its own application identifier, schema version, and exact catalog.
Opening an existing workspace checks its identity, schema and expected snapshot token.
The embedding supplies the token as a unique name for the source lineage and exact committed
head, and supplies an immutable ordered root and adjacency projection for that token.
The embedding owns the workspace pathname and provides exclusive ownership while a call runs.
An open workspace retains its database connection.
Reopen by path only after releasing an old handle and without replacing the file behind it.

The scratch space stores one snapshot token, one optional cursor of at most 66 bytes, and two
indexed sets of fixed-width identifiers.
An initial state has neither cursor nor set members.
An advancing call uses one immediate scratch transaction.
It checks the projection and scratch tokens before reading the cursor and again before
installing an update.
The cursor and mark or pending changes commit atomically.
An insufficient allowance returns without accessing the scratch database or projection.
Source errors, stale tokens, and invalid successors leave the workspace unchanged.
When a commit reports an error, check the durable cursor before reporting its outcome.
Each install advances the cursor to a different encoding.
If storage prevents determining the outcome, return a native indeterminate error outside
the mark unit's unchanged-on-error result.
Stop advancing or querying that handle and reopen and verify the workspace before retrying.
An expected-token membership query uses a separate read transaction and a single indexed
mark lookup.
Membership during marking establishes only a positive result for the supplied snapshot.

The logical allowance covers the operations charged by the mark unit.
Scratch setup, schema validation on open, transaction framing, native B-tree page and journal
work, and projection construction and verification are additional costs.
Mark and pending lookup and mutation use the primary-key B-trees, and pending selection uses
their least key.
The workspace never writes the source database.
This API supplies no sweep eligibility, authority to publish, or native physical budget.


The [native workspace tests](../../src/sqlite/mark/tests.rs) compare one row with 4,097
rows in each set.
Both sizes recorded 16 SQLite VM steps for a present mark lookup and 9 for the least
pending point, with zero full-scan steps, sorts, and automatic-index rows.
These are statement counters. B-tree depth and pager work remain separate.
A fresh process also recovers an interrupted transaction with a verified hot rollback
journal and finds the previous cursor and marks together.
