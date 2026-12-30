---
id: native-primitive-boundary
kind: decision
status: decided
affects: [IH-NATIVE-INPUT-1, IH-NATIVE-OUTPUT-1, IH-NATIVE-OUTCOME-1, IH-NATIVE-CHECKPOINT-1, IH-NATIVE-ROLLBACK-1]
sources: [ironhorse-baseline]
---

# Native execution and heap persistence boundary

## Decision

Expose one-input execution and ordinary heap checkpoint and restore as independent operations.
The caller chooses whether and when to checkpoint a live quiescent heap.
The output records are private to execution until returned to the caller with guest completion.
They carry syscall bytes for the caller to handle under its own policy.
Group staging, automatic prefix replay, input journals and cursors, publication IDs,
reconciliation, disposition, durable outboxes and transport belong to the consumer.
These operations carry no delivery history in the heap encoding.

## Implementation profile

The reference VM at `4c0dfff70` accepts trusted, linked bytecode and checks for a strict entry
opcode.
Its entry check does not verify arbitrary bytecode or admit arbitrary source.
Trusted compilation and any symbol relinking occur before delivery.
A refusal by the relinker can leave provisional changes unless classified as unchanged.
The VM uses a quiescent standalone interpreter with local backing and deterministic Math.
Shared compartment execution, attached external backing, runtime compilers and arbitrary host
callables are refused by this profile.
The built-in emit service is the supported syscall endowment.
The operation drains runnable Promise jobs.
Scheduling external replies, logical GC or cleanup callbacks is outside this contract.
Unresolved promises can exist at quiescence, with restart limited by ordinary snapshot support
for the state in question.
The native vectors compare runs from the same admitted VM seed on a matching release binary
and platform with the same profile, policy, limits and linked input.
Cancellation, deadlines and the dispatch ceiling are operational controls.

## Compatibility

The sole current meter is `ironhorse-meter-U1`.
The native execution profile uses the existing `consensus` feature for deterministic Math.
The ordinary snapshot container, VM row and SQLite store versions remain 26, 6 and 38.
Ordinary U1 heaps with compatible format, boot and host identity use the ordinary readers.
A meter-10 heap requires its matching historical reader.
The meter name and weight digest are checked independently of storage schema.

## Alternatives

An execution operation could require a checkpoint after each successful input.
Keeping the two operations independent lets the caller choose that cadence or defer
persistence across several successful inputs.
