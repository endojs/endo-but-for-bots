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

The offline compiler produces context-1 artifacts for the three mapped Scripts.
The deployment fixture supplies the catalog separately when creating or reopening the VM.
Its larger trusted root drivers include exception handlers beyond the current verifier's
instruction set and are admitted by checking the expected code and symbol digests.
The fixture covers synchronous child execution.
Verified root exception handlers, suspended frames and general artifact selection remain open.

Reproduce both histories, the one-short retry and the changed-home control from the
repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-child-delivery/run.py
```
