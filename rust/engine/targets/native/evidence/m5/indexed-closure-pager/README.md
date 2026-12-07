# SQLite pager activity for native indexed closure wakes

At `541abc303d96f09ea3c7446183e76305d7b62ae9`, the
[object-valued Map fixture](../../../fixtures/native-aot-indexed-closure-objects/run.py)
ran two sequential closure observations in fresh processes at 1,024 and 1,000,000
entries.
The reader used the production `SqliteHeapStore` reclaiming indexed publication path.
The release builds used Rust 1.91.1 and bundled SQLite 3.45.0 on Darwin arm64.
[Build identities](build.json) and the [raw observations](observations.tar.gz) accompany this run.

| Map entries | Cold input | Pager hits | Pager misses | Pager writes | Pager spills |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,024 | Empty attach | 10,366 | 45 | 0 | 0 |
| 1,024 | First point and publish | 10,512 | 70 | 22 | 0 |
| 1,024 | Second point and publish | 10,523 | 71 | 20 | 0 |
| 1,000,000 | Empty attach | 13,788 | 46 | 0 | 0 |
| 1,000,000 | First point and publish | 13,956 | 83 | 24 | 0 |
| 1,000,000 | Second point and publish | 13,970 | 84 | 22 | 0 |

The measurements begin before SQLite open and extend through last close.
The empty control opens, validates and detaches at frontier zero.
The point arms include the same work and a guest delivery that publishes to the store.
In the million-entry first point, attachment alone accounted for 13,583 hits and 33 misses.
The guest delivery at either frontier accounted for six hits and eight misses, with eight
main-file read requests for 32,768 bytes.
At 1,024 entries the delivery accounted for five hits and five misses and requested
20,480 main-file bytes.
Both populations read one Map key and one selected Map row per point.
The matched deliveries consumed 8,114,305 raw units, 123 whole units and 112 dispatches, and
emitted `[2, 2, 0, 7, 1]` and `[3, 3, 0, 7, 1]` at the two frontiers.

| Map entries | Point | Main read requests / bytes, through close | WAL write requests / bytes | Last-close WAL read and main write requests / bytes, each |
| ---: | --- | ---: | ---: | ---: |
| 1,024 | First | 120 / 486,620 | 45 / 90,672 | 22 / 90,112 |
| 1,024 | Second | 121 / 490,716 | 41 / 82,432 | 20 / 81,920 |
| 1,000,000 | First | 133 / 539,868 | 49 / 98,912 | 24 / 98,304 |
| 1,000,000 | Second | 134 / 543,964 | 45 / 90,672 | 22 / 90,112 |

The [SQLite observer](../../../map/pager/cc.py) traces bundled pager counter increments
and requested bytes at Unix VFS entry.
Pager writes count pages handed to SQLite's journal or WAL path.
The VFS counts include separate header and payload requests, plus the last-close
checkpoint's WAL reads and main-file writes.
Each point requested two WAL syncs during publication, then one WAL and one main-file
sync during close.
There were zero last-close pager write increments.
The empty control made no VFS write or sync requests and left its database byte-identical.

## Controls and attribution

Each size has one closed seed.
Before every measured window, the observer runs on a byte-identical copy of the normal
writer's predecessor.
The second window starts from the normal writer's first commit.
The observer-off arm uses the instrumented executable with its switch absent and matches
the ordinary empty control's output and file bytes.
The two builds use the same Rust sources, Cargo features, and store connection settings.
Only the verified bundled SQLite amalgamation is substituted in the observer build.
The observer is enabled only for the isolated window processes, which open one writer
connection each and finish before the independent database audit.
The runner verifies consecutive event numbers and reconciles the live connection's
`sqlite3_db_status` snapshot at close entry with trace totals and any early retired pager
counts.
The final retired-pager sums reconcile the complete window, including last close.

The observed point logs match the ordinary point logs after removing observer records.
The auditor compares publication metadata modulo each writer's fresh commit token and
checks persisted batch frontiers and effects.
The ordinary and observed read bitmaps match, and the independent inventory finds zero
canonical full slot-page transfers to Rust and zero unrelated filler-owner or filler-property
reads at both frontiers.
Both final million-entry databases pass the independent 1,000,000-reference and
999,998-marker audit.

The copy, input digest, seed writer and audit run in the parent or other processes.
Copying and hashing can warm the operating system cache even though each child starts with
a fresh SQLite pager.
The VFS numbers measure call requests and requested lengths, including any requests
satisfied by the operating system cache.
They exclude shared memory and memory-mapped access, kernel I/O coalescing, actual short-read
lengths and device completions.
The Darwin host denied access to the DTrace I/O provider and requires root for disk I/O
tracing with `fs_usage`.
Aggregate `iostat` would lack per-probe attribution and its sysctl call was also denied.
Physical storage-device counts remain unmeasured.
These are two deterministic points per population and do not establish an upper bound on
SQLite work or cold-device latency.

## Reproduction

Use a clean checkout of the pinned revision with the initialized Moddable submodule,
Rust 1.91.1, cached Cargo dependencies, Python 3.12 or later and the Unix default C compiler.
The runner builds offline in the external output directory.
Its commands build the producer from the engine workspace and the paired consumers from
the repository root.
From this evidence directory, run:

```sh
bash reproduce.sh /path/to/pinned-checkout /path/to/new-output
```

To recheck the retained raw pair without rebuilding:

```sh
out=$(mktemp -d)
tar -xzf observations.tar.gz -C "$out"
python3 -B run.py "$out" --verify
```
