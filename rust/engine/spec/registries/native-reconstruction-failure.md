---
id: native-reconstruction-failure
kind: registry
target: rust
depends: [native-delivery, native-publication]
affects: [IH-DLV-ROLLBACK-1, IH-DLV-STAGE-1, IH-DLV-QUIESCENCE-1, IH-DLV-WORK-1, IH-PUB-ATOMIC-1]
---

# Recover the authoritative head after private replay fails

Extend the [delivery vectors](native-delivery-vectors.md) on the two M3 backends.
At `bb209a861` a replay mismatch invalidates the adapter even when the committed history
is available. The original mismatch control inspected the store directly.

## Failed reconstruction

Stage A and separately change its recorded receipt or an output byte.
Exhaust B. Require an engine mismatch, one charged replay attempt and zero staged work.
In a separate SQLite history displace the original head with a winner at the same ordinal.
Require a store mismatch and zero prefix executions against the winning state.
Drop the failed group and restore the readable authoritative head on the same adapter.
Report the failure to the caller. Do not resubmit any inputs automatically.
An empty publication must fail and the full committed tuple must match the winner or seed.
Submit one fresh input at the next durable ordinal and observe only its new output.

Keep cost and attempt observations of the failed group available separately from the
next group's admission allowance.
A deterministic refusal or changed outcome during replay signals an engine failure.
Preserve operational failures such as a store read error.
If authoritative restore also fails, report both causes and keep execution and publication
unavailable until a successful fresh attachment.
This recovery attaches a new group after invalidation.
It cannot use the previous group's reserve to replay an input against a different head.

## Unpublished continuation

A creates a shared lexical value of 73, waits for two successive replies and emits 41.
B observes 73, adds seven, replies with nine and runs an expensive suffix in a queued job.
Use a funded probe to establish exact and one-short budgets.
Abort and reopen. Restage A, run B one short and resubmit only B at exact fuel.
Require the funded receipts and the ordered effects [41], [42,73], [43,80], [44,9,80].
After publication and reopen observe 89, resolve twice and require [46,89], [45,11,89,1]
and [47,100]. The completion flag checks the suffix reached its final iteration.
Keep these black-box observations separate from direct proof of the failed instruction
and independent absolute price qualification.
