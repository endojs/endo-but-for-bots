---
id: weak-dirty-reference-closure
kind: hole
about: [HEAP-RECORDS-1, HEAP-ROOTS-1, WEAK-STATE-1, WEAK-COMPAT-1]
found-by: spec-author
class: clarification
status: open
---

# A referenced weak identity can be new and have no alternate committed path

A new key or map value can be reachable from staged records alone when a
delivery ends. Treating staging as semantic tracing can omit required points
or turn them into permanent roots.

## Resolution

Qualify a dirty-reference closure independent of mark reachability. Publish
valid, complete point relationships even where only weak records refer to new
identities. Exercise staged overlay reads, rollback of new identities, exact
transfer validity, no scans in wake or commit, and eventual cleanup under a
qualified collector.
