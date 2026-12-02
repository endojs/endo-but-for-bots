---
id: switch-plan
kind: behaviour
target: rust
world: open
prefix: SWITCH-PLAN
depends: []
upstream: [ecmascript:spec.html]
---

# Strict Script switch control-flow plan

This compiler unit builds the control-flow skeleton for a strict Script `switch` from
the parsed case and default headers.
It handles default dispatch and fallthrough independently of expression and statement lowering.

## Contract

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clause {
    Case,
    Default,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Discriminant,
    EnterScope,
    Test { clause: usize, on_match: usize },
    Jump { to: usize },
    Body { clause: usize },
    LeaveScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    DuplicateDefault { clause: usize },
    Capacity,
}

pub struct SwitchPlan { /* private */ }

impl SwitchPlan {
    pub fn steps(&self) -> &[Step];
}

pub fn plan_switch(clauses: &[Clause]) -> Result<SwitchPlan, PlanError>;
```

The Rust declarations use semicolons to omit function bodies.
Clause indices refer to positions in the input slice.
Branch targets refer to positions in the returned step slice.
Neither index is a bytecode offset.

The compiler retains the parsed discriminant, case selector expressions and body fragments.
It validates the grammar and static semantics, including cross-clause lexical declaration conflicts,
and uses the plan to place and link their lowered instructions.
`Discriminant` evaluates the discriminant and obtains its value in the surrounding scope.
`EnterScope` creates the one shared case-block lexical scope, instantiates its declarations,
and starts the switch completion value at ECMAScript `undefined`.
`Test` evaluates the indexed selector inside that scope, obtains its value and branches by
strict equality with the saved discriminant.
`Body` runs the indexed clause's statements, including an empty list when present.
`LeaveScope` restores the surrounding scope and yields the switch completion value.

A body that completes normally replaces the accumulated completion value only if its value
is nonempty, then proceeds to the next step.
The nearest breakable statement handles an unlabelled break. When the switch handles it,
the compiler takes the same scope-exit path as normal completion, preserving the last
nonempty completion value.
Other abrupt completions from inside the case scope restore the surrounding scope on their
outward route. A body completion with an empty value takes the accumulated value before
that routing.
An abrupt discriminant completes in the surrounding scope without entering the case scope.
These execution obligations belong to the compiler and runtime consuming the plan.
The plan itself does not evaluate guest expressions, resolve labels or encode bytecode.

## Requirements

- **SWITCH-PLAN-INPUT-1** — For every input slice, inspect the clause tags in increasing index
  order. If a second `Default` is encountered, return `DuplicateDefault` with that index before
  constructing or reserving output storage. Remaining clause tags need not be read.
- **SWITCH-PLAN-LAYOUT-1** — For an input of `n` clauses with `c` cases and at most one
  default, the successful plan has exactly `n + c + 4` steps in this order:
  `Discriminant`, `EnterScope`, all tests, one jump, all bodies, `LeaveScope`.
  Indices are zero-based. The first step is the entry. The returned slice contains owned
  plan data and can be borrowed repeatedly with the same contents after the input is dropped.
- **SWITCH-PLAN-TEST-1** — The test sequence has one `Test` per `Case`, in increasing clause
  index order. Its `clause` is that input position, and its `on_match` is the step index
  of that same clause's body. An unmatched test proceeds to the next step, including the jump
  if it was the last test. No test targets a test or jump.
- **SWITCH-PLAN-DEFAULT-1** — The jump targets the step index of the default body when one
  exists and the step index of `LeaveScope` otherwise.
- **SWITCH-PLAN-BODY-1** — Emit exactly one body for each input clause in input order, with
  `clause` equal to its index. Normal continuation is the immediately following step.
  On a switch-targeted break, the consumer uses the final step index as its exit target.
- **SWITCH-PLAN-WORK-1** — After validation and before writing any output step, compute the
  total step count without overflow and reserve storage for it. Return `Capacity` if the
  count does not fit in `usize` or the reservation fails. A successful build uses work
  linear in the number of clauses, constant auxiliary storage beyond the output buffer,
  and constant call-stack depth. The builder neither invokes callbacks nor imposes a clause
  count limit beyond representability and output-buffer reservation.

## Vectors

Each row calls `plan_switch` with `C = Case` and `D = Default` in the given sequence.
`E` is `Discriminant`, `S` is `EnterScope`, `T(i,j)` is `Test { clause: i, on_match: j }`,
`J(j)` is `Jump { to: j }`, `B(i)` is `Body { clause: i }`, and `L` is `LeaveScope`.
A step sequence is the exact contents of `steps()`.
For each successful row, call `steps()` again after dropping the input buffer and compare the
same sequence.

| ID | Input | Outcome | Requirements |
| --- | --- | --- | --- |
| V1 | `[]` | `E S J(3) L` | SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-DEFAULT-1 |
| V2 | `[D]` | `E S J(3) B(0) L` | SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1 |
| V3 | `[C,C]` | `E S T(0,5) T(1,6) J(7) B(0) B(1) L` | SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1 |
| V4 | `[C,D,C]` | `E S T(0,5) T(2,7) J(6) B(0) B(1) B(2) L` | SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1 |
| V5 | `[D,C]` | `E S T(1,5) J(4) B(0) B(1) L` | SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1 |
| V6 | `[C,D]` | `E S T(0,4) J(5) B(0) B(1) L` | SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1 |
| V7 | `[C,D,C,D,D]` | `DuplicateDefault { clause: 3 }` | SWITCH-PLAN-INPUT-1 |

For 65,536 consecutive cases on a host able to allocate the plan, the step count is 131,076.
The first test is `T(0,65539)`, the last test is `T(65535,131074)`, the jump is
`J(131075)`, and the last two steps are `B(65535) L` (SWITCH-PLAN-WORK-1).

## Decisions

- [switch-plan-shape](../decisions/switch-plan-shape.md) uses an owned sequence of indexed virtual
  steps with one shared exit (SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1
  and SWITCH-PLAN-BODY-1).
- [switch-plan-input](../decisions/switch-plan-input.md) admits guest-derived clause tags through
  a typed input boundary and gives duplicate defaults precedence over output capacity failures
  (SWITCH-PLAN-INPUT-1 and SWITCH-PLAN-WORK-1).

## Open questions

The existing aggregate compiler limits apply. Hosts can select stricter compilation budgets.
  [switch-plan-input](../decisions/switch-plan-input.md) records the boundary choice affecting
  SWITCH-PLAN-INPUT-1 and SWITCH-PLAN-WORK-1.
