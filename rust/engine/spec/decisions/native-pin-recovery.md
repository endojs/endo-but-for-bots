---
id: native-pin-recovery
kind: decision
status: needs-owner
affects: [IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-WAKE-RELEASE-1, IH-MAP-PUBLISH-1]
sources: [ironhorse-baseline]
---

# Recover an outstanding object-handle publication

## Decision

Choose the comparison that a fresh consumer must perform after it loses the private VM
journal and the writer may have committed.
Both options preserve the [single authoritative history](../nodes/native-publication.md).
Neither requires a general receipt database.
The [object-handle trial](../registries/native-map-pin-publication.md) uses one exclusive
owner and at most one outstanding attempt.

## Alternatives

1. Retain or reconstruct the attempted request from the consumer's recoverable input
   source. Bind the original head, scope, frontier, publication ID, ordered requests,
   selected names and consumer transaction data. Compare that intent with the latest
   durable proof and recheck the selected rows and output in one view.
   The proof establishes which outcome committed.
   This option avoids a mandatory second durable write.
   It cannot independently compare the committed result with a lost, privately
   computed result.
2. Prepare the attempt before submitting the write.
   Include a commitment to the computed outcomes, raw receipts, output and exact
   typed identities in the prepared description.
   Give the consumer an opportunity to save it durably before submitting the frozen
   attempt. Block further execution and journal changes while prepared.
   A fresh process can compare the committed outcome with that independent commitment.
   The handoff may require another durable write before each publication.

## Evidence

The current consumer's `publish` drains the private journal and computes the
request digest immediately before calling the verified checkpoint.
Its unresolved submission lives in the current process.
The durable head and latest proof survive writer loss, while an independently
computed commitment cannot be reconstructed from a guest input alone.
A trusted input source can identify a request without knowing the resulting heap slots.
Keep the conventional M3 and M4R1 paths unchanged.

Test termination before submission, before commit and after commit.
Before confirming absence require exclusive ownership, writer settlement, unchanged
expected head and absence of the proposed new bindings.
A matching ID with different requests, an unexplained head, a partial binding or
an unavailable proof cannot confirm either outcome.
For a committed pin-only input exercise zero output and later output disposition.
The owner may resume at the covered frontier only after the outstanding attempt
is reconciled.
