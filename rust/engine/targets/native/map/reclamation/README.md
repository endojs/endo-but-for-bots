# Measure M6P1 SQLite row reclamation

From the repository root, pass the locked `libsqlite3-sys` SQLite source directory.
The driver verifies the amalgamation digest and compiles it into a temporary probe.

```sh
here=rust/engine/targets/native/map/reclamation
python3 -B "$here/run.py" /path/to/libsqlite3-sys-0.28.0/sqlite3 > /tmp/m6p1-cost.json
```

The driver reads the SQL for both DELETE statements, the batch cap, and the Map tables
and index from the store source.
It seeds synthetic Map rows directly, closes the seed writer, and starts each measured
transaction on a new exclusive connection in WAL mode with full synchronous writes.
It truncates the WAL before measurement and reads the WAL size after commit, before
closing or checkpointing the connection.
The size includes the file header and per-frame headers when the transaction appends frames.
Pager cache counters span BEGIN through COMMIT.
The statement status counters cover the DELETE.
The resulting JSON also records the query plan, physical rows and unchanged logical inventory.

The live-owner cases increase the current tail from 16 to 131,072 rows while holding
the number of eligible rows fixed.
The retired-owner case increases eligible rows past the batch cap.
The driver checks that the DELETE VM steps stay constant within each pair.
A negative control disables the generation bound on the primary-key seek and checks
that the statement then does work proportional to the live tail.
VM steps do not count B-tree page traversals within a SQLite instruction.
Read the pager counters and WAL frame counts separately.

The probe covers the production DELETE and its WAL transaction.
The consumer tests exercise the full Rust API, including the directory and publication
head checks, attachment lease, guest behavior and recovery.
The synthetic fixtures do not represent guest slot encodings or a full heap.
