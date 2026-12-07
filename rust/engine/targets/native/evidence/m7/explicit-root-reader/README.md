# Explicit root throw historical reader qualification

This experiment exercises the local native delivery persistence boundary with two independently
built executables.
The historical reader uses the profile-5 implementation at
`1667a21843c8f212cc0d3292c72db30adb9b3ac3`.
The successor reader uses the public test fixture at
`81420bd8baf1782cc0dafc1dadf5272f0c173039` and its explicit-root-throw implementation
from `76eba9f662016f0092c6299b2c5d94e11a5d565d`.
Each executable keeps its revision's normal source-derived schedule fingerprint.
The same small test bridge uses the normal public Endo adapter and allocator SQLite store
in both executables.

## Frozen checks

1. Create one historical and one successor history in separate processes using their own
   catalogs and immutable profile fingerprints.
   Publish the historical `point` delivery and the successor literal `throw`.
   Expect frontier 1 and respectively `[[2,2,0,7,1]]` and
   `[[31,73],[32,73],[33,73]]` as the only pending batches' record payloads.
2. Run the successor reader against the historical database and the historical reader against
   the successor database.
   Require `StoreError::Snapshot(SnapshotError::SignatureMismatch { .. })` at the normal
   SQLite open gate.
   Compare each closed database's SHA-256 and journal sidecar inventory before and after.
3. Open each history using its matching executable in a new process.
   Verify the original frontier and payloads, deliver the historical `point` a second time
   (expect `[[3,3,0,7,1]]`), and deliver the successor `readThrowWrite` (expect `[[73]]`).
   Publish both and reopen both again in independent processes.
   Check frontier 2, the transaction bytes, both ordered batches, and their proof chain and
   occurrence identities.

The experiment uses fresh histories, observes typed refusals, and exercises the pinned reader
without introducing a migration path.

## Recorded run

On arm64 macOS with Rust 1.91.1, the two cross-reader opens returned the typed signature
mismatch and left the SQLite file digests and sidecar inventory identical.
Both matching readers continued their own histories and reopened at frontier 2.
The [run record](result.txt) includes the build revisions, executable and database digests,
and committed receipts.

## Reproduce

Use a checkout with both commit objects, the initialized Moddable submodule, Python 3.12 or
later, and the locked Cargo dependencies available locally.
Generate the four XS embedding bundles using the [Endo build instructions][endo-build].
The runner copies those generated bundles into each source tree and reports their digests.
The native delivery qualification does not execute them.
Run from the repository root.

```sh
python3 -B rust/engine/targets/native/evidence/m7/explicit-root-reader/run.py
```

The runner extracts both source trees and the pinned XS sources into a temporary directory.
It adds the same local bridge to each test harness and calls the existing fixture builder for
that revision.
It builds with the existing native-delivery feature set, dependency lock, and separate isolated
Cargo target directories so neither build can reuse artifacts from the other.
Each access uses a separately launched test process, and the runner removes its temporary
sources, binaries, and stores on exit.

[endo-build]: ../../../../../../endo/README.md
