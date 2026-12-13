---
id: worker-crash-tests
kind: upstream
source: worker-baseline:rust/thixotrope-ironhorse-worker/tests/checkpoint.rs
section: Subprocess recovery
lines: 114-181
sha256: 601a16a4a8d7e7a4d22c371ec520fcc13cc0be4c1c4beeadb646debcbe639af4
affects: [IH-POLICY-STOP-1, IH-POLICY-REQUEST-1]
---

A failed request must leave the reservation usable.
After a lost reply the committed token selects the durable state.
Neither an ordinary supervised close nor disconnect commits pending edits.
