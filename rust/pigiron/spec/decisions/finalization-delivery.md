---
id: finalization-delivery
kind: decision
status: decided
affects: [FINALIZE-DISCOVERY-1, FINALIZE-DELIVER-1, FINALIZE-ORDER-1, FINALIZE-DURABLE-1, ELIGORDER-KEY-1, ELIGORDER-ADMIT-1, ELIGORDER-NEXT-1, ELIGORDER-RESUME-1]
---

# The consumer schedules registry cleanup

## Decision

The consumer submits a replayable cleanup delivery for a vat.
Until the consumer schedules a delivery, a quiet vat remains asleep.
The VM derives callback eligibility from the authoritative logical history.
Private storage maintenance may prepare evidence for that determination.
Callback execution, job draining, fuel exhaustion and output publication follow the
[delivery contract](../nodes/finalization-registry.md).

## Alternatives

The owner considered automatic scheduling from deterministic guest activity and
selected explicit cleanup deliveries to give the consumer control over waking a vat.
