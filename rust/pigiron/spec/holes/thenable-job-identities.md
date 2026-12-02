---
id: thenable-job-identities
kind: hole
about: [PROMISE-ENQUEUE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [promise-jobs]
---

# A queued thenable must preserve its full identity fields

The second round identified a queue implementation which narrowed the promise, receiver and
callable identities in a thenable job to 32 bits. The earlier checks compared full-width
reaction jobs but used small identities for thenable jobs.

## Resolution

Accept the finding and port the independent [full-width check](evidence/promise-jobs/adv-thenable-identities.rs).
Rerun mutant P55 against the new check before locking the unit.

The ported check killed P55 in the 56-mutant rerun.
