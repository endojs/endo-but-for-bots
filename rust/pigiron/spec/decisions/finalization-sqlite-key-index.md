---
id: finalization-sqlite-key-index
kind: decision
status: convention
affects: [FINALIZE68-LAYOUT-1, GCQUERY-BOUND-1, GCQUERY-SQLITE-1]
---

# Keep SQLite registration keys in a separate index

## Decision

Use a unique composite index on the logical space and key of each registration record.
Store its body in a STRICT rowid table.
The SQLite adapter owns the rowid. Guest identities and the order of registry operations
derive from the logical key.
Verify cold page acquisitions independently of the bytes SQLite returns to Rust.

## Alternatives

The original trial stored the key and body together in a WITHOUT ROWID tree.
SQLite could acquire overflow pages for an adjacent registration when checking the
length of a selected held value, even when the query returned just its length.
The measured workload and accepted bounds are in the
[GC query qualification registry](../registries/gc-query-qualification.md).
