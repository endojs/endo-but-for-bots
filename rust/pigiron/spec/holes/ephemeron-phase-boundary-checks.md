---
id: ephemeron-phase-boundary-checks
kind: hole
about: [EPHMARK-EPOCH-1, EPHMARK-BUDGET-1, EPHMARK-ROOTS-1, EPHMARK-RETRY-1, EPHMARK-ACTIVATE-1, EPHMARK-COMPLETE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [ephemeron-mark]
evidence: [spec/holes/evidence/ephemeron-mark/phase-faults.json, spec/holes/evidence/ephemeron-mark/phase-checks.txt, gen/ephemeron-mark/check/adv-phase-boundaries.rs]
---

# Marking checks at budget, binding, ordering and resumed incidence boundaries

Seven faults survived the original eleven checks.
F01 deferred a step when exactly one of two sufficient grants exceeded its minimum.
F08 and F39 accepted source and scratch bindings that agreed with each other but
differed from the expected snapshot.
F05 compared root successors using truncated identifiers.
F02, F03 and F04 changed the required mark probes when a resumed incidence row had
overlapping guard or value identifiers.

## Resolution

Four checks exercise the independent grant dimensions, matching foreign bindings,
full-width root order and the exact sequence of guard and value probes after resumption.
All four passed on the original marker and each of the seven faults failed its
corresponding check.
