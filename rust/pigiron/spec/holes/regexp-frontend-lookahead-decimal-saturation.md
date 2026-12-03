---
id: regexp-frontend-lookahead-decimal-saturation
kind: hole
about: [REFLOOK-DECIMAL-1]
found-by: adversary-checks
class: check-gap
status: open
evidence: [spec/holes/evidence/regexp-frontend-lookahead-v2/auxiliary/results.txt]
---

# Saturation value in successor frontend decimal escapes

Mutant `S10` changes the required saturation from 1,048,577 to 65,536.
Both variants reject the selected escape as Pattern.
The exact eligibility comparison uses the retained source digits, and a successful
admission can emit only capture slots 0 through 63.
That leaves the specific internal saturation requirement untested by the public suite.

## Resolution

The [isolated probe](evidence/regexp-frontend-lookahead-v2/auxiliary/probe.rs)
records the escape decoder's value for `\9000000` before the reference postpass.
The original records 1,048,577 and the exact mutant records 65,536.
The [public ledger](../../gen/regexp-frontend-lookahead-v2/mutation.json) retains the gap.
