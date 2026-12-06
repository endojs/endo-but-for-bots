---
id: pending-cleanup-retention
kind: hole
about: [RECLAIM-LIVE-1, RECLAIM-RETAIN-1, RECLAIM-DEAD-1, WEAK-LIVE-1, WEAK-COLLECT-1, GCQUERY-ROLES-1]
found-by: spec-author
class: contradiction
status: resolved
applied: [heap-reclamation, persistent-weak-collections, gc-store-queries]
---

# An unreachable registry can still supply a callable finalizer

RECLAIM-DEAD-1 required removal of “unreachable heap and execution records”.
After a registry becomes eligible and loses its last guest path, removing the owner
would make direct cleanup impossible. Rooting it at the next logical GC would
contradict the rule that a dead owner then loses its registrations.

## Resolution

RECLAIM-RETAIN-1 and its paired vector distinguish storage obligations from
RECLAIM-LIVE-1. RECLAIM-DEAD-1 removes only records outside those obligations.
WEAK-LIVE-1, WEAK-COLLECT-1 and GCQUERY-ROLES-1 place semantic invalidation
at logical GC for admitting profiles. Direct cleanup can still access its held
WeakMap key. Another logical GC first retires the owner.
The [qualification gap](weak-reclamation-certification.md) remains open for adapters.
