# Observe SQLite work during M4R1 cold wake

The [wake startup registry](../../../../spec/registries/native-wake-startup.md)
specifies the measurement and the [native gate](../../README.md) lists build prerequisites.
Run from the repository root with Python 3.12 or later, the pinned Rust toolchain, a
populated offline Cargo cache, the pinned Moddable checkout and the Unix default C compiler.
The runner uses a new output directory for the source, release builds, and raw observations.

```sh
here=rust/engine/targets/native/map/pager
out=$(mktemp -d)
python3 -B "$here/run.py" "$out/pair"
python3 -B "$here/run.py" --verify "$out/pair" > "$out/pair/summary.json"
```

Both release builds run the original M4R1 matrix, including the parent marker oracle.
The fixture itself checks the committed frontier and transaction and the persisted output against
the proof and marker oracle.
The fixture reports raw fuel, which determines whole and remaining fuel at its fixed limit.
Each build creates its own closed seeds, copies them for each child, and runs the alias child
against that build's committed edit.
Each measured case runs in a fresh child, which starts before opening SQLite and ends after
closing its writer.
This procedure gives a cold SQLite pager cache.
The parent copies and hashes the input files, so those reads can warm the operating system cache.

The runner reuses the startup trial's release build and artifact checks.
It leaves the baseline source unmodified.
For the observed arm it adds phase markers and passes through child diagnostics in the disposable
Rust test harness.
Its C compiler wrapper verifies the locked bundled SQLite amalgamation and substitutes an
instrumented copy only for that compiler input.
Both builds use the same Cargo feature set, VM source, consensus settings, and native connection
settings.
The run records source, fixture, SQLite, compiler, executable and log identifiers in
`manifest.json`.
Verification checks the tool and raw build and runtime log digests, rechecks the release
artifacts, and runs the independent matrix checker.
The observed parent digests the closed input database, WAL and rollback journal for each case.
The digest excludes the transient shared-memory index.

## Counter semantics

| Observation | Units and scope |
| --- | --- |
| Cache hit and miss | Calls where SQLite increments the corresponding pager cache counter |
| Cache write | Pages counted by SQLite in its pager write counter, including pages handed to WAL writes |
| Cache spill | Spill counter increments in the SQLite pager |
| Read and write | Calls and requested bytes entering the Unix VFS file methods, including requests serviced by the OS cache |
| Sync | Calls entering the Unix VFS sync method |
| Status | A nonresetting `sqlite3_db_status` snapshot at the start of connection close |
| Retired pager | Lifetime totals read from each pager immediately before SQLite frees it |

The observer logs each increment at the native pager counter site.
The independently sampled close-entry connection totals and previously retired pager totals
reconcile the pre-close sum.
The observer continues to log requests during last-close checkpoint and teardown.
The sum of all retired pager lifetimes independently reconciles the full pager trace.
The verifier also requires consecutive event numbers and a final event count emitted after
SQLite close teardown.
VFS requests are broken out by main database, WAL, rollback journal and other files.
The ordinary fixture output handles guest observations and logical reads.
Cache writes and VFS writes count different operations and cannot be added.

The observation includes the Rust phases for open, attach, delivery, metadata checks, publication,
detachment, proof and close.
The harness's setup phase precedes SQLite open.
The publication phase includes publication's internal reconciliation.
The parent oracle, seed writer, file copies and digest reads are outside the measured child.
The probes leave memory-mapped file access, shared-memory traffic, file allocation, truncation,
locking, deletion, actual bytes returned by short reads, and storage-device I/O unobserved.
The measurement does not cover interrupted publication recovery, allocator activity, or
attribution to individual SQL statements or Map record classes.
Child diagnostic buffering consumes extra memory, so this tool cannot measure fixture memory
or give representative latency.
