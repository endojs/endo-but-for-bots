---
id: native-aot-trial
kind: decision
status: convention
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-AUTHORITY-1, IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FRAME-1, IH-RSM-FUEL-1]
sources: [ecmascript, ironhorse-baseline]
---

# Use a disposable native AOT trial profile

## Decision

Wrap existing unlinked portable code and symbols with the
[fixed experimental packet](../registries/native-aot-trial-packet.md).
Use bounded referenced-artifact validation at open and defer unrelated artifact bodies.
Rebuild executable linked buffers from verified bytes.
Use immutable trusted pregrants and a loader-only binary.
Preserve retained readers and use independent reversible scratch histories for the new tuple.
Qualify literal, closure, suspension and the M4 combined fixture in order.
Use the [native portable closure contract](../registries/native-aot-closure-trial.md)
and its independently derived metadata for the closure step.

## Alternatives

An independent instruction set requires new lowering and a second execution contract.
Eager discovery of every executable body can violate the selective-wake budget.
Versioned release digests, policies and migration belong to the
[release decision](native-artifact-boundary.md).
