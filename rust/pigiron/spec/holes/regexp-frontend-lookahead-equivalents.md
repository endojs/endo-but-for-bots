---
id: regexp-frontend-lookahead-equivalents
kind: hole
about: [REFLOOK-WORK-1, REFLOOK-NORMAL-1, REFLOOK-CLASS-1]
found-by: adversary-checks
class: clarification
status: resolved
applied: [regexp-frontend-lookahead-v2]
evidence: [spec/holes/evidence/regexp-frontend-lookahead-v2/classified-native.txt]
---

# Equivalent mutations in the successor frontend

| Mutant | Equivalence of the exact edit |
| --- | --- |
| `S55` | The zero-fuel return precedes the changed debit, so the subtraction always has a positive operand. |
| `S19` | A deferral introducer is recorded before parsing its body, and later recognized introducers have strictly increasing offsets. Retaining the first recorded introducer therefore retains the minimum. |
| `S47` | The changed branch needs a raw dash following a singleton with another dash and a possible endpoint ahead. An eligible preceding atom would already have consumed the first dash as the range separator. An ineligible preceding raw dash would require the same state at an earlier position, which cannot be reached from class start or the restart after a range. |
| `S48` | Changing NoDash to initial after a singleton changes the range condition only in the same unreachable state as `S47`. |

## Resolution

Exclude the four edits from the deterministic public mutation denominator.
The classified run records 61 candidates, 49 kills, three invalid outcomes and five open
gaps in addition to these four equivalents.
