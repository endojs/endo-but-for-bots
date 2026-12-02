---
id: object-descriptors-interface
kind: decision
status: convention
affects:
  - object-descriptors
  - REALM-LOCKDOWN-1
  - REALM-HARDEN-1
  - HEAP-RECORDS-1
sources:
  - upstream:ecma262-realm
---

# Ordinary descriptor transition boundary

## Decision

Use one Rust descriptor transition library for ordinary own property definitions and
shallow ordinary integrity levels.
The host VM owns descriptor acquisition and validation, key ordering, prototype links,
exotic dispatch, and staging of complete descriptors in the existing delivery overlay.
The transition input supplies opaque guest value and callable identities so the contract
applies both to live and restored descriptors without binding the VM to a record encoding.
A refusal or semantic no-op avoids a descriptor write.
The VM implements deep traversal and graph preflight for native harden as specified by the
realm profile.

## Alternatives

- Own the property table inside this library. Ordinary updates would need a table adapter
  or full materialization for a point-record heap, and the unit would also own key order.
- Fold guest descriptor conversion and exotic internal methods into the transition library.
  Ordinary definition would then depend on VM callback, execution, and storage interfaces.
