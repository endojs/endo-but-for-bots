---
id: admission-restart
kind: hole
about: [REALM-EVALUATE-1, HEAP-RECORDS-1, HEAP-ROOTS-1]
found-by: spec-author
class: clarification
status: resolved
applied: [realm, heap]
---

# An admitted script may have no closure pointing to it

A child holds a grant for an admitted script that has never run.
Tracing only object and closure edges at checkpoint would allow an implementation to lose
the script or the grant before the child's first evaluation.

## Resolution

The reachable compartment retains its admission table, the compiler-established binding,
and the reference to the exact artifact bytes. A separate compartment grant must name
that binding even when two targets use the same artifact.
On restart the grant remains scoped to that compartment's restored identity.
A runtime-only process can exercise it without source text or compilation.
The heap and realm vectors cover invocation of an admission-only script, an ungranted
target, and lazy detection of invalid stored code before executing that artifact.
