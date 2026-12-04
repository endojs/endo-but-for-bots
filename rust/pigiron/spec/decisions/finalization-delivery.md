---
id: finalization-delivery
kind: decision
status: decided
affects: [FINALIZE-DISCOVERY-1, FINALIZE-DELIVER-1, FINALIZE-ORDER-1, FINALIZE-DURABLE-1, ELIGORDER-KEY-1, ELIGORDER-ADMIT-1, ELIGORDER-NEXT-1, ELIGORDER-RESUME-1]
---

# The consumer schedules registry cleanup

## Decision

Logical garbage collection runs to completion without calling guest finalizers.
It records which registrations are eligible.
The consumer makes a separate replayable cleanup call to run guest finalizers.
The consumer owns external queues and decides when to submit inputs and publish effects.
Neither operation requires the consumer to manage an internal cursor or cancel a job.
Until the consumer schedules a delivery, a quiet vat remains asleep.
The VM derives callback eligibility from the authoritative logical history.
Private storage maintenance may prepare evidence for that determination.
Callback execution, job draining, fuel exhaustion and output publication follow the
[delivery contract](../nodes/finalization-registry.md).

## Alternatives

The owner considered automatic scheduling from deterministic guest activity and
selected explicit cleanup deliveries to give the consumer control over waking a vat.
Combining discovery and callbacks in one call would prevent a consumer from completing
collection and publishing its results before any guest finalizer runs.
