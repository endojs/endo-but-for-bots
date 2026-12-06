---
id: ecma262-promise-order
kind: upstream
source: ecmascript:spec.html
section: HostEnqueuePromiseJob
lines: 12239-12256
sha256: edb1e7e827d1a4e2d145362b3d60b61ed6a3c7503f1ee571a065fc81ef2c7ac4
affects: [IH-DLV-ORDER-1, IH-DLV-QUIESCENCE-1]
---

Promise jobs run in enqueue order with the required execution environment.
[ECMA-262, HostEnqueuePromiseJob](https://262.ecma-international.org/16.0/#sec-hostenqueuepromisejob)
