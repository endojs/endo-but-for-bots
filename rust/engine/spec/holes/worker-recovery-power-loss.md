---
id: worker-recovery-power-loss
kind: hole
about: [IH-RECOVERY-HEAP-1, IH-RECOVERY-CUT-1, IH-RECOVERY-REPLAY-1, IH-RECOVERY-STORAGE-1]
found-by: spec-author
class: check-gap
status: open
---

# Storage failure coverage

Use the [storage fault vectors](../registries/worker-storage-fault-vectors.md)
to distinguish returned I/O errors, reconstructed database images and faults at a
real storage boundary.

Process death can exercise a lost reply or interrupted promotion.
It cannot establish power-loss behavior during WAL flush, checkpoint folding or directory
sync, or exercise every torn-write interleaving.
Inject storage faults at those boundaries and compare with the two admissible recovery
records before claiming complete coverage.

## Current evidence and remaining checks

The worker check exercises ten returned host filesystem errors and a refused WAL
write in a separate worker process.
It also reopens reconstructed images with a missing WAL suffix, a partial commit
frame and an interrupted copy of a changed page into the main database.

The images use bytes captured from successful commits.
They do not establish which writes had reached storage when a sync or close failed.
Exercise failures during SQLite WAL sync and the final fold, then check recovery
through the transport using the actual surviving heap, journal and metadata.
Record any device power interruption separately, including its storage configuration.
