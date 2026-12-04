---
id: finalization-native-cleanup-boundary
kind: decision
status: convention
affects: [finalization-native69-cleanup]
---

# Native development cleanup uses a new Script tuple and separate ordered inputs

## Decision

The provisional engineering boundary reserves profile and checkpoint format 69, fuel
schedule `pigiron-script-work-69`, locked manifest v34 and SQLite layout 6 for
explicit development provisioning on an empty native lineage.
A logical GC call uses a distinct empty input.
A cleanup input has one positive unsigned 64-bit callback limit in an eight-byte big-endian payload
within an already typed consumer envelope. A checked unsigned 64-bit ordinal counts
sealed logical GC inputs independently of the arbitrary-width ordinary input frontier.
Each call runs to completion or failure under its own deterministic fuel balance.
The VM drives bounded collection steps internally.
Finalizer selection reads the eligible index left by completed collection and subsequent
edits. The consumer may publish between calls or stage them in one group.
Guest finalizers and their FIFO drain share the cleanup call's fuel balance. The initial
tariff charges canonical logical work and selected payload bytes. Guest execution
inherits the profile-68 schedule and native limits. Recovery replays unpublished
inputs from the committed frontier and uses the publication marker to resolve
ambiguous outcomes.

These conventions let native qualification measure the consumer boundary, enforce
rollback, and preserve historical format interpretation while the successor's
typed storage layout and proofs are developed.

## Alternatives

Reusing format 68 would make the same format admit both active-only and cleared
registrations, weakening exact admission and historical decoding. Persisting
in-flight guest continuations would add a checkpoint safety point inside a delivery
and require a new representation for provisional execution and effects.
Deriving order by narrowing the ordinary input frontier would impose a u64 ceiling
based on unrelated input traffic. Starting delivery from a backend wake or sweep
signal would let storage timing decide which effects can run.
