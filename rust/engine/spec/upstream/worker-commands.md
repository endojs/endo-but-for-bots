---
id: worker-commands
kind: upstream
source: worker-baseline:rust/thixotrope-ironhorse-worker/src/main.rs
section: Bootstrap and checkpoint commands
lines: 525-664
sha256: 702172f286fcd461e18829c4a1304771b5e5559e8765c64ab83c81430e1cde4f
affects: [IH-POLICY-BOOT-1, IH-POLICY-STOP-1, IH-POLICY-REQUEST-1]
---

The previous worker checkpointed even a disposable bootstrap.
A supervisor can recover only a published reference, so the earlier bootstrap write
can be deferred to the first explicit request in supervised mode.
Standalone callers can reopen their original path and rely on the boot checkpoint.
