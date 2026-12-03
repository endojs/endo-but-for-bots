---
id: bigint-representation-bounded-work
kind: hole
about: [BIGINT-REPR-BOUNDS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [bigint-representation]
---

# Constant view setup and requested-window work

S47 and S48 scan inputs while setting up their checked views.
S49 and S50 scan full inputs during import and export even for empty or
one-unit windows.

## Resolution

The independent probes recorded SIGXCPU for all four mutants and returned
success for the original split operations.
The [ported bounded-work check](evidence/bigint-representation/adv-wide-bounded-work.rs) isolates the
four entry points under a two-second CPU budget in child processes.
All four controls failed the ported check.
The test distinguishes these full scans on the reviewed Unix host.
The reviewed source establishes the bound in terms of source units visited.

[Mutation lineage](evidence/bigint-representation/mutation-lineage.tsv) · [Review and receipts](evidence/bigint-representation/review.md)
