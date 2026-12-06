# Selective wake evidence

The [negative controls](red/README.md) show eager work in the M3 trial.
The earlier [indexed control](../README.md#map-controls) selects a row but decodes adjacent
marker bodies in the same slot page.

A fresh GPT-6.2 Sol check writer received only the assigned [packet](packet.sha256) and a
request for a numeric pilot oracle, budgets and sensitivity checks.
The task used a separate context with a shared filesystem.
The [original submission](independent/pilot.py) and its [digest](independent/first.sha256)
precede production edits.
Its synthetic self-test checks the evaluator, without measuring an engine.
The target still needs measured events, adverse controls, review and adjudication.
Keep physical and logical counters distinct.
A single SQL result row cannot establish a bound on SQLite page visits.

From this directory check the original submission and input hashes.

```sh
(cd independent && shasum -a 256 -c first.sha256 && python3 pilot.py self-test)
(cd ../../../../spec && shasum -a 256 -c ../targets/native/evidence/m4/packet.sha256)
```
