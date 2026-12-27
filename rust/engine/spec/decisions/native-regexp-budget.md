---
id: native-regexp-budget
kind: decision
status: decided
affects: [IH-NATIVE-REGEXP-1]
sources: [ironhorse-baseline]
---

# A bounded match budget for the regular expression comparison

## Decision

Give both engines of the differential regular expression check the same match budget,
and treat a case that runs out of it on either engine as a skip.
A generated pattern can backtrack for hours on both engines: nested optional and bounded
groups of `.*` did so in the fuzz harness, past the fuzzer's per-input time limit.
A budget turns that case into a bounded outcome the harness can recognize.
Calling it a skip, rather than comparing the aborted results, keeps the advisory meter's
drift between the engines from showing up as false divergences.

## Alternatives

Raising the fuzzer's time limit leaves an exponential case unbounded.
Reporting a one-sided abort as a divergence would flag cases where the engines'
step counts differ only slightly near the budget.
Keeping such patterns out of the generator entirely cannot be done by syntax alone,
since bounded quantifiers over `.*` groups still nest into a polynomial of high degree.
