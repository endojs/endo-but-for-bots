---
id: regexp-lookahead-equivalents
kind: hole
about: [RELOOK-UTF16-1, RELOOK-ASSERTION-1, RELOOK-ORDER-1, RELOOK-REPEAT-1, RELOOK-CAPTURE-1, RELOOK-SCRATCH-1, RELOOK-STORAGE-1]
found-by: adversary-checks
class: clarification
status: resolved
applied: [regexp-matcher-lookahead-v2]
---

# Observable equivalents in the mutation run

These nine changes survived both public suites.
The ruling concerns the exact patches in the [mutation ledger](evidence/regexp-matcher-lookahead-v2/mutations.json).

| Mutant | Equivalence argument |
| --- | --- |
| `S20` | Every admitted nonempty source decodes at least one character. Empty source yields zero characters, and preparation failure yields no Input. |
| `S28` | After failed positive resolution the next step is Fail. A subsequent paid Resume overwrites all registers, a successful enclosing negative restores its entry registers, or failure returns no match. A propagation or resource abort exposes no register values. This is observational equivalence despite the explicit restoration rule. |
| `S37` | This exact reverse Clear traversal pays the same indistinguishable events. All selected registers are undefined before entering the child, and a partial clear followed by abort exposes no registers. Ascending slot order remains required by the algorithm and reviewable in source. |
| `S47` | Identity control with the same source before and after. |
| `S48` | Each outstanding action corresponds to a distinct ancestor in the bounded strict prefix tree, across the running and suspended scopes. An iteration close is consumed before another iteration starts. The 1024-term quota keeps the state below either continuation limit. |
| `S49` | Every live assertion frame is a distinct ancestor and a valid 1024-term tree has at most 1023 live frames. |
| `S50` | An extra spare node stays within quota-bounded storage and preserves triggering debit order and failure mapping. Allocation strategy and environment-dependent failure occurrence are outside deterministic equivalence. |
| `S51` | Dropping the empty choices vector sooner changes only backing storage lifetime. Its release is unmetered and deterministic results and bounds agree. |
| `S52` | The mutation still pays Clear and leaves the slot undefined. An already-undefined slot needs no physical write to achieve that state. |

## Resolution

Classify these nine as equivalent under the deterministic matcher contract.
The [initial run](evidence/regexp-matcher-lookahead-v2/initial-mutation.txt) had 69 candidates, 12 invalid,
16 killed, one timeout, and 40 surviving.
The [ported run](evidence/regexp-matcher-lookahead-v2/ported-mutation.txt) had 69 candidates, 12 invalid,
43 killed, one timeout, and 13 surviving.
The port added eleven tests across two files and converted 27 public survivors to kills.
After excluding these nine equivalents, the public-suite numerator is 44
(43 kills and one timeout) and the denominator is 48, giving 91.7%.
The four remaining survivors are [public allocation gaps](regexp-lookahead-allocation-fault.md).
The isolated allocation probes are separate evidence and do not alter these public figures.
