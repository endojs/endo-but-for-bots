---
id: retained-traceability
kind: constraint
scope: [native-delivery-primitives, native-checkpoint-primitives, native-regexp-differential, native-uint8array-harden, native-uint8array-harden-resume, worker-checkpoint-recovery]
targets: [rust]
---

# Traceability for retained native code

- **IH-TRACE-1** — Map every retained requirement to production paths, an owner and an
  evidence recipe. Record inherited test mappings and independent witnesses separately.
- **IH-TRACE-2** — Check the current ownership inventory and reconcile executed witnesses
  against exact case names. A missing or stale integrated result leaves the affected
  requirement open.
