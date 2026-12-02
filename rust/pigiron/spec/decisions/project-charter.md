---
id: project-charter
kind: decision
status: decided
affects: [language, aot, realm, heap, store, sqlite, meter, turn, browser, test262, safe-rust, spec-first, workload-measurement]
sources: [upstream:hardenedjs, upstream:specgraph-method]
---

# PigIron's project charter

## Decision

Build a deterministic, metered, orthogonally persistent Hardened JavaScript VM in safe Rust
for native and browser WebAssembly hosts.
Compile strict scripts ahead of time to verified portable bytecode.
The first release targets the ECMAScript 2025 strict Script grammar and standard library
under the [deterministic realm profile](realm-capabilities.md).
Validate the release against the applicable strict variants of the official Test262 corpus.
Native lockdown and compartments provide the authority boundary.
Deferred dynamic source compilation requires its own deterministic compilation budget.

For the same logical inputs and budget, reopening a compatible snapshot is invisible to
guest code, including code that resumes an await in a later delivery.
Use an incremental backing store interface with a native SQLite adapter.
Represent the locked default intrinsic graph by stable identities reconstructed by the engine.
Measure one native Map lookup from a cold wake with a million distinct persisted object values.

Run each inbound delivery until the machine quiesces or exhausts its budget.
Keep outbound system calls private until the consumer publishes the associated state.
The trusted consumer owns one authoritative history and controls checkpoint timing.
Fuel exhaustion rolls back the failed delivery and permits replay with a larger budget.

Derive the engine and independent checks from reviewed specifications.
Field reports can motivate workloads. The PigIron graph supplies their acceptance criteria.

## Alternatives

Profile compatibility, the artifact format, deterministic charges, checkpoint publication
and permitted dependency boundaries have separate decision records.
