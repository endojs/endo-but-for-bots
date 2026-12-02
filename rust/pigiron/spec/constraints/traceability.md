---
id: traceability
kind: constraint
scope: all
targets: [rust]
check: trace
---
# Traceability

> Library entry. A project copies this file into its own `spec/constraints/`
> and may narrow `scope` (to a list of node ids) there. The workflow tool
> mechanises checks by the requirement IDs below, so keep them unchanged.
> The citation forms (how a check names the requirements it verifies, how
> the implementation cites a requirement, and where a none-citation goes)
> are defined by the unit's target.

- **TRACE-1** Every requirement ID in a node is cited by at least one check in
  `gen/<id>/check/`, in the check citation form of the unit's target (for
  example, at the start of a check's name).
- **TRACE-2** Every requirement ID in a node is cited by at least one
  implementation citation in `gen/<id>/` outside `check/`, placed on the
  part of the implementation that exists because of it. A requirement that
  needs no implementation of its own is listed in a none-citation, with the
  reason, at the place the unit's target defines for it.
- **TRACE-3** No implementation citation, none-citation or check citation
  names an ID that does not exist in the spec.
