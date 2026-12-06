# Native guest-created compartment restart

A delivered strict Script created two compartments and kept both objects in its globals.
The child with a grant evaluated the exact source `globalThis.home;` against its own global.
The other child saw the specified guest error for the same source.
In a separate history that granted both children the same Script, the guest observed 7 and 90.

| Delivery | Raw fuel | Whole fuel | Dispatches |
| --- | ---: | ---: | ---: |
| Create children, install closures, emit observations | 27,509,528 | 419 | 378 |
| Invoke retained closures, uninterrupted | 24,684,648 | 376 | 347 |
| Invoke retained closures after a fresh SQLite open | 24,684,648 | 376 | 347 |
| Two children granted the same home Script | 8,013,216 | 122 | 104 |
| Source and constructor refusals | 26,593,336 | 405 | 382 |
| Receiver and argument authority checks | 38,990,640 | 594 | 558 |

The invocation checked the child's home, a global lexical shadowing an own property,
closure identity, sibling closures sharing an activation, and a second independent activation.
Both arms produced identical ordered byte outputs.
On a separate cold attempt with 375 whole fuel, the delivery exhausted its budget.
A new open at the seed checkpoint completed the same input with 376 whole fuel.
The final guest state and allocator records matched byte for byte between arms.
Changing a retained closure's home to the root object caused the restore check to refuse
before dispatch and preserved the compared guest, allocator and publication records.
The test's local transaction carries an independent expectation for comparing restored
function bodies, aliases and environments.

The [ordinary control](../../fixtures/native-aot-child-delivery/ordinary.md) pins the complete
root inputs, ordinary code and symbol atoms, exact fuel receipts, ordered output bytes and
logical SQLite state at the three published checkpoints.
The offline compiler packages the same ordinary atoms as context-2 profile-4 root artifacts
and continues to produce context-1 profile-3 artifacts for the three mapped Scripts.
The consumer verifies each root envelope, checks the pinned artifact ID and authorizes the
exact source compiled into the deployment fixture before opening the store.
The publication profile identifies the admitted root artifacts and the separately supplied
child catalog.
The same cold budget covers all of these verifications and the install artifact used to check
restored callables.
The runner deletes the loose code, symbol and UTF-16 input files before launching the consumer.
The consumer carries the trusted source bindings and artifact IDs.
An [independent table check](../../../../ironhorse-runtime/tests/root_driver_artifact.rs) compares
all 22 handler records, including the two inside a nested function, with ordinary bytecode offsets.

The compiler-free consumer refuses a truncated root artifact, changed root metadata, a mapped
artifact substituted for the invocation and a valid root artifact substituted for a different
pinned root.
These attempts preserve the published checkpoint and produce no dispatch or effects.
This fixture qualifies synchronous child execution and the exception handlers in the frozen
root drivers.
Suspended frames and queued guest work retain their separate qualification.

Reproduce the histories, one-short retry and refusal controls from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-child-delivery/run.py
```
