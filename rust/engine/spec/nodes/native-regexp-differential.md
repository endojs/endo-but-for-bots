---
id: native-regexp-differential
kind: behaviour
target: rust
prefix: IH-NATIVE
depends: []
---

# Compare regular expression matches with the XS pin under one budget

## Contract

The fuzz harness compares one generated regular expression case, a pattern, flags,
subject and start offset, on ironhorse and on the XS oracle.
Both engines match that case under the same bounded match budget.
A match that runs out of the budget is a bounded outcome of the case, not a hang and
not a divergence.

## Requirements

- **IH-NATIVE-REGEXP-1** — The differential regular expression check gives each engine
  the same match budget, a fixed count of dispatched steps.
  The XS oracle receives that count in raw meter units at the XS regular expression
  metering rate; ironhorse receives it as its own step budget.
  When the budget runs out, the engine abandons the match and reports it as aborted.
  An aborted XS match keeps its compiled result, so a pattern that compiled is not read
  as a rejection.
  A case aborted on either engine is a skip: its match results are not compared and
  it is not reported as a divergence.
  The two engines' step counts may drift, so one engine may finish a case under the
  budget while the other aborts; that case is a skip too.
  XS consults its meter only on a backward step, so its match may run up to a pattern's
  length of forward steps past the budget before it stops.
  The unbudgeted oracle call keeps its prior results and never reports an abort.
  The whole-program regular expression surface, whose oracle run has no match budget,
  replaces a pattern whose ironhorse match runs out of the budget with a literal pattern.
  The input of each such past finding is kept as a regression seed of the targets it
  reached.

## Vectors

The unit tests of `rust/engine/ironhorse-fuzz/src/regexp.rs` annotated with this
requirement: an ordinary match is unchanged by the budget, a catastrophic backtracking
case aborts on both engines and is a skip, and the surface generator replaces unbounded
patterns.

## Decisions

See the [budget decision](../decisions/native-regexp-budget.md).

## Open questions

The native target runs these tests with the fuzz crate's unit tests, not as a recorded
native witness.
