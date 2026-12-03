---
id: regexp-matcher-reservation-outcome
kind: hole
about: [REMATCH-SCRATCH-1, REMATCH-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher]
---

# Reservation errors preserve their class and debit prefix

`adv-rm-allocation-misclassified` returned the logical scratch quota error for a failed storage reservation.
See the [initial mutation results](evidence/regexp-matcher/initial-mutation.txt).

## Resolution

`scratch_reservations_report_allocation_errors` runs a native component test using a Rust collection test double.
A simulated reservation error after Enter or Fork returns Allocation, and the paid event ends the trace.
The unmodified implementation is built separately for every public behavioral test.
This observation covers the error path, without measuring an actual system allocator.
The [retained checks](../../gen/regexp-matcher/check/adv-scratch-collection.rs) run in native Rust qualification.
The [native Cargo receipt](evidence/regexp-matcher/native-cargo-receipt.json) records the
pinned compiler, empty feature sets, source and lockfile digests, and test target results.
