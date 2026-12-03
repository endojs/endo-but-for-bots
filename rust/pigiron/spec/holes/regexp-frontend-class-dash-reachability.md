---
id: regexp-frontend-class-dash-reachability
kind: hole
about: [REFRONT-CLASS-1, REFRONT-WORK-1]
found-by: adversary-checks
class: outside-contract
status: resolved
applied: [regexp-frontend]
---

# A singleton class atom and its following raw dash

A mutation resets the no-dash continuation to the start-of-class flag after an atom
was parsed as a singleton. It survived the public native checks.

## Resolution

The source decision to consume a range separator is made at the preceding atom.
An internal raw dash followed by a range endpoint is already consumed by that decision.
For the first possible difference between the original and the changed version, consider
an atom read as a singleton, immediately followed by raw dash. If the preceding atom
was eligible for a range, that dash can only precede the closing bracket or the end of
input. It cannot start a range there. A raw dash at the beginning of the class or
following a completed range is already eligible in both versions. Induction over the
common prefix leaves no reachable first difference in output or debit sequence.
The internal flag value is unobservable. Classify the edit as equivalent.
See the [mutant definition](evidence/regexp-frontend/semantic-mutants.json) and the
[recorded classification](evidence/regexp-frontend/classification.txt).
