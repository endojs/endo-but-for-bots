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
The file discriminator reads the fixed 16-byte SQLite signature and four-byte application ID.
After connection setup, reopen uses six SELECT or pragma statements for the application ID,
version, journal mode, catalog, snapshot and cursor.
The catalog query selects at most four rows and returns only fixed-size declaration numbers
and root page numbers.
It checks the exact three declarations inside SQLite and rejects inconsistent table names,
duplicate entries, extra objects and aliased root pages.
Variable catalog cells are compared only after SQLite checks their types and bounded
widths. Their bodies do not cross into the adapter.
The snapshot and first pending selectors only return 32-byte BLOBs for present valid
rows. A present malformed pending row fails instead of appearing to exhaust the queue.
The cursor selector distinguishes a SQL NULL initial cursor from a malformed body and
returns a BLOB only at an admitted wire width of 1, 33, 34 or 66 bytes.
The cursor decoder still rejects an invalid tag, width and variant combination.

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
Both sizes recorded 16 SQLite VM steps for a present mark lookup and 18 for the least
pending point with its guarded body selector, with zero full-scan steps, sorts, and
automatic-index rows.
These statement counters exclude connection setup and SQLite's internal schema loading,
parsing and catalog validation, including work before the catalog SELECT can run.
The guard limits selected data crossing into the Rust adapter.
SQLite B-tree depth, page reads, overflow pages, recovery and engine-side allocation
remain separate native costs.
Focused tests exercise overflow-width snapshot, cursor and pending data and an extra catalog
declaration with a large SQL body and a conflicting catalog with matching SQL declarations.
A fresh process also recovers an interrupted transaction with a verified hot rollback
journal and finds the previous cursor and marks together.
