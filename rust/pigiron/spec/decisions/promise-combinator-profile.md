---
id: promise-combinator-profile
kind: decision
target: rust
status: convention
affects: [LANG-PROFILE-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1, HEAP-RECORDS-1, INTRINSIC-V14-ID-1, INTRINSIC-V14-SHAPE-1]
sources: [upstream:ecma262-promise-combinators, upstream:ecma262-promise-combinator-iteration]
---

# Promise Combinators profile choices

## Decision

Use Script and checkpoint profile 29, work schedule 29 and locked manifest v14 for the
two Promise combinators. Select the matching consumer delivery variant only at fresh
lineage provisioning. The methods occupy their ES2025 Promise constructor clause positions,
preserving the predecessor key order. The locked shape follows the realm decision.

Persist callable element functions, an aggregate header and independently addressed input
slots. Represent the common allSettled once-only state in the slot that both functions
address. Keep the result and callback identities independent of process or cache lifetime.
Reuse Promise.all's 65,536-input ceiling per aggregate and the inherited allocation,
staged delivery, string, reaction and job ceilings. Charge constant logical work for one
slot and callback at a time and debit separately before each result index.
The existing atomic publication policy applies to all new work.

## Alternatives

A manifest-only release would expose callable entries without compatible capture state
and work accounting. A single variable-size record for the list would make an ordinary
callback read and rewrite proportional to the number of inputs. An independent flag in
each allSettled callback would allow the opposite branch to overwrite the same index.
