---
id: publication-uncertainty
kind: hole
about: [TURN-DELIVERY-1, STORE-FAILURE-1, SQLITE-ERRORS-1]
found-by: spec-author
class: contradiction
status: resolved
applied: [store, turn, sqlite]
---

# A missed publication acknowledgement can trigger premature replay

The driver times out while an attempt may still publish.
A reader can see the old frontier while the submitted attempt remains pending.
Replaying the input at that point risks executing an input that is about to become committed.

## Resolution

The sole driver establishes that the original attempt can no longer publish before using a
fresh read of the authoritative head to reconcile the attempted checkpoint.
A matching publication marker confirms the new frontier and original ordered output.
An unchanged expected head establishes nonpublication only after the earlier attempt is settled.
If neither result can be established, the driver pauses execution and the attempted batch remains
undispatched.
