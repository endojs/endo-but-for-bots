---
id: native-aot-staged-resume
kind: registry
target: rust
depends: [native-aot-suspended-admission, native-delivery, native-publication]
affects: [IH-RSM-FRAME-1, IH-RSM-JOBS-1, IH-RSM-FUEL-1]
---

# Retry settlement from an unpublished prefix

Use the profile 5 [combined inputs](native-code-restart-vectors.md) and publish the seed
at frontier 1. Execute A (`prefix`) and hold its outcome privately at quiescence.
Execute B (`fulfill` or `reject`) in the same session.
The last public frontier must still be 1 after A and after a fuel refusal in B.
Read the committed predecessor, including its ordered output and heap, at both boundaries.

Discard the failed working session. Restore the committed seed and resubmit A privately
with its original limits, bounding its replay to the original dispatch count.
Compare its full delivery outcome, including ordered bytes, gross and net work and remaining
fuel, against the first execution. Replay contributes a single copy of A to the group.
Retry B with fresh fuel and publish both inputs together at frontier 3.
The group carries A's output followed by B's outputs in their original order.
On reopen, verify the suspended finally frame and finish the guest history.
Compare against an uninterrupted group on the same publication schedule.
Use the memory store and native SQLite, including a fresh process after the group commits.

Run an exact receipt and one-short control for each branch.
Use a second, independently specified fuel limit for the repeated loop in the fulfilled
branch. For this arm, publish the expected check location before executing the candidate.
Record the relative dispatch ordinal and prior and attempted raw totals at exhaustion.
Distinguish these observations from independent derivation of the complete debit schedule.
The full [F1 case](native-code-restart-harness.md) also covers the integrated M4 layout
and physical schedules.
