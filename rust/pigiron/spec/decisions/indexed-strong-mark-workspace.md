---
id: indexed-strong-mark-workspace
kind: decision
status: convention
affects: [MARK-EPOCH-1, MARK-ROOTS-1, MARK-EDGES-1, MARK-COMPLETE-1, MARK-RETRY-1, MARK-BUDGET-1]
---

# Indexed strong marking workspace

## Decision

The marker reads an immutable graph through strict root and edge successor seeks.
The graph adapter supplies snapshot-bound, reversible node identities and a private indexed
workspace for marks, pending nodes and a fixed-width cursor.
Each advancing transition installs a cursor and up to two index edits as one workspace
transaction.
Reopening requires one cursor lookup followed by indexed workspace operations.
Construction and qualification of the indexes remain adapter work.

The [native maintenance boundary](native-reclamation-boundary.md) leaves private staging
outside the authoritative guest snapshot and reserves publication to the consumer.

## Alternatives

An in-process set supports pauses but loses completed work when the process terminates.
Serializing that set at every interruption requires work proportional to the marks already
discovered.
The indexed workspace lets the adapter resume with work determined by the next transition
and its index seeks.
