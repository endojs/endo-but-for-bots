---
id: regexp-lookahead-trailing-quotas
kind: hole
about: [RELOOK-PARSE-1, RELOOK-LIMIT-1]
found-by: adversary-code
class: clarification
status: resolved
applied: [regexp-matcher-lookahead-v2]
---

# Field quotas on a trailing term

Once the root closes, a following Class with 1,025 members satisfies both the
trailing-term predicate and the class member quota predicate.
The error and the observable event order depend on which predicate applies first.

## Resolution

After paying ValidateTerm, reject the trailing term with InvalidProgram without opening it.
The same oversized Class in the tree reports Resource(Program) before ValidateMember.
A lack of fuel for the ValidateTerm debit takes precedence in both cases.

The [native regression](evidence/regexp-matcher-lookahead-v2/adv-trailing-quotas.rs)
checks the error, remaining fuel and trace in both positions.
