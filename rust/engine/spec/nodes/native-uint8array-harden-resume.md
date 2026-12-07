---
id: native-uint8array-harden-resume
kind: behaviour
target: rust
prefix: IH-U8H
depends: [native-uint8array-harden, native-checkpoint-primitives]
---

# Resume native Uint8Array hardening from SQLite

## Contract

The caller explicitly checkpoints a seed containing the view, shared buffer and guest
graph to a native SQLite store and closes it.
A fresh process restores that seed and executes the same strict Script as the uninterrupted
control.
After a fuel abort, the caller discards the attempted live state and explicitly restores
the durable seed.

## Requirements

- **IH-U8H-RESUME-1** — From a reopened seed, hardening must give the same guest observations,
  fuel and bounded work as the uninterrupted control.
  Set the fuel allowance one whole computron below the successful receipt and require
  exhaustion while the durable store still holds the seed and its original guest state.
  An exact-budget retry from the restored seed must succeed.
  The caller explicitly checkpoints the successful retry as one successor.
  In another fresh process, reopening that successor must preserve the guest observations,
  including byte aliases, identity relationships and frozen ordinary descendants.

## Vectors

The [common vector packet](../registries/native-uint8array-harden-vectors.md) defines
`RESUME` and the expected observations.

## Decisions

- [Native view behavior and work](../decisions/native-uint8array-harden-contract.md)
- [Retained-code qualification](../decisions/retained-code-qualification.md)

## Open questions

See the pilot holes and the native evidence recipe.
