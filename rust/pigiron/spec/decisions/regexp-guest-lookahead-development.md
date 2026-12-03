---
id: regexp-guest-lookahead-development
kind: decision
target: rust
status: convention
affects: [REGUEST-ROUTE-1, REGUEST-INGRESS-1, REGUEST-LIMIT-1, REGUEST-WORK-1, REGUEST-RESULT-1, REGUEST-ATOMIC-1, REGUEST-DURABLE-1, REGUEST-QUAL-1]
---

# Native development routing for RegExp lookahead and numeric references

## Decision

The guest Script and imported checkpoint bytes are untrusted inputs, so the
behaviour node is open-world at the existing admission boundaries.
Reserve the next currently unassigned native development profile, 44, for
this RegExp-only increment. Keep the v18 manifest and qualify it by explicit
selection. The extra admitted source changes what identical raw RegExp records
can mean, and successor construction and exec can pay new events. Selecting
by the existing tuple boundary preserves readers and schedules for prior
artifacts and checkpoints. The [String method registry](../registries/script-string-slice-code-units.md)
assigns its subsequent development tuple to profile 45.

Profile 44 remains an opt-in development tuple with no release or browser
promotion. The existing owner adjudication concerning successful interior
surrogate probes remains in the RegExp roadmap.

## Alternatives

Retrofitting 43 would make the same persisted source depend on the reader
version. Bumping the manifest would introduce a new intrinsic identity for
the same intrinsic surface. Reserving another number would leave an
unnecessary gap in the retained development sequence.
