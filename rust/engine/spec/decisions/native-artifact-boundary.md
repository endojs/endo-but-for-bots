---
id: native-artifact-boundary
kind: decision
status: needs-owner
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-AUTHORITY-1, IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FUEL-1]
sources: [ecmascript, ironhorse-baseline]
---

# Verify existing lowered code before native use

## Decision

The disposable trial adopts the distinct [trial convention](native-aot-trial.md).
The decisions below govern production integration and release.
Optional conversion and changes to retained legacy behavior require their own review.

### Owner decisions

- Assign a checkpoint/store integrator for the shared M3–M5 publication tuple,
  root inventory and schedule commitments before parallel production integration.
  Assign wire and checkpoint compatibility identifiers and an explicit historical reader
  policy. Decide whether historical conversion is warranted or explicit refusal suffices.
- Approve the release language boundary, exact source contexts, the authorization model for
  guest-created compartments, source reflection policy and the persistence or reattachment of
  grants. Approve how future grant changes affect admitted closures and dormant frames.
- Select the admitted meter definition with the M3 accounting owner. Preserve the existing
  observable meaning of ironhorse-meter-10 and assign a fresh version to observable changes.
  Align the choice with M4 if its durable Map path changes the selected logical charging.
- Approve declared verifier ceilings, loading and grant limits, and backend compatibility.
  Temporary harness limits and byte fixtures do not assign production defaults.

## Alternatives

An independent instruction set would require a new compiler mapping and interpreter contract.
A wrapper can reuse opcode semantics while adding a canonical and verified boundary.
Scoped first-use verification can reduce reopen work. Compare it with eager validation using
verified metadata and failure observations before approving a compatibility tuple.

## Evidence

Pin canonical bytes, the independent decoder and malformed-input observations before revising
production admission. The runtime must start in a fresh process without an available source
compiler or fixture source files. An in-process test with the compiler left available is a
retained control. Audit configuration, transitive compiler dependency and guest entry points.

Use ECMA-262 for enabled execution semantics, including
[runtime compilation policy](https://262.ecma-international.org/16.0/#sec-hostensurecancompilestrings)
and [Function.prototype.toString](https://262.ecma-international.org/16.0/#sec-function.prototype.tostring).
