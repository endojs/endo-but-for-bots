---
id: weak-dirty-reference-closure
kind: hole
about: [HEAP-RECORDS-1, HEAP-ROOTS-1, WEAK-STATE-1, WEAK-COMPAT-1, WEAK67-DURABLE-1]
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

## Native profile 67 coverage

The publisher follows staged closure and lexical binding references, bound targets and
captures, Promise state and reaction records, and the basic slots of a suspended await.
Corrupt companion records exercise rollback in MemoryStore and SQLite.
A guest keeps a closure and a resolver in a WeakMap, resumes its suspended async
function after SQLite reopen, and observes the same value and fuel as continuous execution.

The shared plain-function header alone cannot distinguish an ordinary function from a
closure whose previously published closure record a privileged store editor erased.
Validation of bytecode-dependent arrow and class records, specialized continuation
slots, and suspended generator frames remains open.
Reclamation has its own [certification requirements](weak-reclamation-certification.md).
