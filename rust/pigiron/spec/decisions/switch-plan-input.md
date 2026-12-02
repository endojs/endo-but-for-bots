---
id: switch-plan-input
kind: decision
status: convention
affects: [switch-plan, SWITCH-PLAN-INPUT-1, SWITCH-PLAN-WORK-1]
---

# A switch plan reads guest-derived clause tags through a typed compiler boundary

## Decision

Treat the unit as open-world because untrusted source determines the ordered clause tags
and clause count.
Accept a genuine Rust slice of case and default tags without reading guest values or
calling guest code.
Validate through the first repeated default before reserving output storage, report that
clause's ordinal, and use a distinct capacity error for an unrepresentable or unallocatable
plan.
There is no independent clause limit in the planner.
The enclosing compiler enforces the existing artifact and source limits. Binding planner acceptance to a second
limit would give untrusted source another way to exhaust a compiler budget.

## Alternatives

- Add a planner-specific maximum clause count checked before reading any tags.
  SWITCH-PLAN-INPUT-1 and SWITCH-PLAN-WORK-1 would include a new limit and priority, and
  sufficiently long inputs with duplicate defaults would report a limit instead.
  That limit would need coordination with total compiler work across nested statements.
