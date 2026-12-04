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

The native publisher authenticates the defining executable and compartment grant for
reached staged closures and suspended frames.
Closures sharing an executable reuse its verified program during the proof.
The verified function entry or suspension site determines which point records to inspect.
These include lexical captures, bound targets and arguments, class and arrow companions,
pending completions, iterators, and partially built literals and classes.
Generator frames check their suspension opcode and delegate.
Async generator frames check the request, its result capability, and its scheduler owner.

When a new weak row refers to an existing pending Promise, the publisher checks changes
to its reaction count and each touched reaction.
It can prove a contiguous extension from the previous nine-byte state and the distinct
staged indices without reading the historical reaction list.
The async generator queue uses its prior header and affected request ordinals similarly.
MemoryStore and SQLite corruption checks verify that failed publication preserves the
previous head.

In the [native guest suite](../../tests/weak_collections.rs), a fresh SQLite process
resumes an await through a saved resolver, a delegated generator inside a finally block,
and an async generator with two outstanding requests.
It also invokes a nested class that captured a derived constructor's scope.
Each case compares the guest's observations and the fuel of both subsequent deliveries
with continuous execution.

Reverse ownership remains open for standalone edits to indirect companions such as an
old Promise value, capability or async generator drain handler.
The shared plain-function header alone cannot identify a closure whose earlier closure
record a privileged raw store editor erased.
Whole-checkpoint transfer and collection still need complete role coverage.
Reclamation has its own [certification requirements](weak-reclamation-certification.md).
