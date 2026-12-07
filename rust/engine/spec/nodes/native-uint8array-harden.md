---
id: native-uint8array-harden
kind: behaviour
target: rust
prefix: IH-U8H
depends: []
---

# Harden a native Uint8Array

## Contract

A strict Script calls the VM-provided native `harden(view)` on a directly admitted,
fixed-length, attached Uint8Array with the standard prototype.
The guest supplies the buffer and ordinary properties before hardening.
Proxies, detached views and resizable backing buffers follow the existing general path
where admitted.
The harness reports guest observations and measures only the delivery that calls harden.
The [vectors and harness interface](../registries/native-uint8array-harden-vectors.md)
specify the concrete pilot cases.

## Requirements

- **IH-U8H-SEM-1** — Return the same view and make it nonextensible.
  Freeze ordinary own data properties and the reachable ordinary graph, including shared
  descendants, cycles and properties keyed by symbols.
  Preserve data descriptor values and enumerability, and clear writability and configurability.
  Preserve ordinary accessor functions and enumerability and clear configurability without
  invoking either getter or setter.
  Freeze those accessor functions as reachable graph members.
  Indexed descriptors and byte contents stay unchanged by hardening, and indexed bytes remain
  writable through the hardened view and overlapping views.
  A repeated harden preserves identity and all these observations.
- **IH-U8H-WORK-1** — For an identical ordinary descriptor graph, require identical hardening
  fuel and bounded scratch allocation across the fixture lengths, offsets and backing populations.
  Neither of hardening's passes may enumerate, materialize, intern or read an indexed byte,
  nor traverse the backing payload.
  Measure name-table additions attributable to indexed keys and scratch allocation alongside
  key and byte operation counters.
  Increasing the ordinary graph must increase charged traversal work.
  Allocation, fixture population, checkpoints and reopening are outside the measured phase.

## Vectors

The [common vector packet](../registries/native-uint8array-harden-vectors.md) defines
`SEM` and `WORK` and their expected observations.

## Decisions

- [Native view behavior and work](../decisions/native-uint8array-harden-contract.md)
- [Retained-code qualification](../decisions/retained-code-qualification.md)

## Open questions

See the pilot holes and the native evidence recipe.
