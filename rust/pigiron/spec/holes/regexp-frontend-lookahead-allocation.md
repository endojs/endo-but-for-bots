---
id: regexp-frontend-lookahead-allocation
kind: hole
about: [REFLOOK-PROJECT-1, REFLOOK-WORK-1, REFLOOK-LIMIT-1]
found-by: adversary-checks
class: check-gap
status: open
evidence: [spec/holes/evidence/regexp-frontend-lookahead-v2/auxiliary/results.txt]
---

# Allocation refusal during successor frontend projection

The public Cargo suite leaves four live gaps under allocation refusal.
Projection of a single admitted atom distinguishes the exact mutations when a safe
test-only capacity substitution forces the selected reservation to fail.

| Mutant | Violation under controlled refusal |
| --- | --- |
| `S42` | Eager reservation returns Allocation before any Project debit, even at zero fuel. |
| `S43` | A paid Project returns Program instead of Allocation. |
| `S44` | Infallible reservation panics after a paid Project on capacity overflow. |
| `S58` | Ignoring refusal lets the subsequent push grow the vector and return a term. |

## Resolution

The [isolated probe](evidence/regexp-frontend-lookahead-v2/auxiliary/probe.rs) checks the returned
error, exact fuel balance, and unchanged trace suffix.
Zero fuel preserves the armed injection selector in the original.
One credit pays Project and returns Allocation, and the unarmed control succeeds.
The test invokes real safe Rust vector operations with a deliberate capacity overflow.
That mechanism exercises refusal handling without exhausting memory.

The [public ledger](../../gen/regexp-frontend-lookahead-v2/mutation.json) retains all four gaps.
The [auxiliary transcript](evidence/regexp-frontend-lookahead-v2/auxiliary/reproduced-results.txt)
covers these exact mutations at the tested projection site.
