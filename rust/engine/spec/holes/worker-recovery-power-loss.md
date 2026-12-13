---
id: worker-recovery-power-loss
kind: hole
about: [IH-RECOVERY-HEAP-1, IH-RECOVERY-CUT-1, IH-RECOVERY-REPLAY-1]
found-by: spec-author
class: check-gap
status: open
---

# Storage failure coverage

Process death can exercise a lost reply or interrupted promotion.
It cannot establish power-loss behavior during WAL flush, checkpoint folding or directory
sync, or exercise every torn-write interleaving.
Inject storage faults at those boundaries and compare with the two admissible recovery
records before claiming complete coverage.
