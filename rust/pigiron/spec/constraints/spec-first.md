---
id: spec-first
kind: constraint
scope: all
targets: [ts, rust]
---

# Source and independent verification

- **SPEC-AUTHOR-1** — Derive PigIron contracts from the owner's requirements, pinned primary
  sources, and recorded design choices.
  Field observations may motivate a workload or a question to measure.
  Derive the expected outcome independently from the PigIron contract.
  Keep other engines' designs, code and test suites outside the generation inputs.
  Retain provenance for each external behavioral dependency.
- **SPEC-TRACE-1** — Before accepting a generated unit, link every behavior requirement to the
  implementation and independent checks that realize it. Independent implementer and check
  writer receive the same reviewed spec and vectors. Reviewers exercise the boundaries, record
  findings as holes and challenge the checks with plausible mutations. A changed requirement
  reopens its affected units; evidence determines which downstream changes are needed.
