# Cold SQLite work through the public delivery adapter

A fresh native process reopened a populated M6A1 SQLite history through Endo's public
delivery adapter and called a retained child closure selected by its guest object key.
Both the fulfilled and rejected await histories had already collected, notified finalizers,
and published an empty repeat notification.
The probe mutated the closure, observed overlapping views and resumed the continuation.
The consumer published the effects, then checked the newly committed output.
The ordinary public-adapter fixture compared the complete history with MemoryStore and
audited all distinct values before and after the probe.
The [scale fixture](../authorized-consumer-scale.md) describes the input programs.

| Live Map values | Retained await | Empty wake misses | Full wake hits / misses | Pages written | Guest delivery hits / misses | Guest main-file read bytes |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1,024 | Fulfilled | 48 | 18,031 / 82 | 19 | 228 / 6 | 24,576 |
| 1,024 | Rejected | 49 | 18,134 / 83 | 20 | 228 / 6 | 24,576 |
| 1,000,000 | Fulfilled | 49 | 21,440 / 89 | 19 | 257 / 9 | 36,864 |
| 1,000,000 | Rejected | 51 | 21,585 / 91 | 20 | 257 / 9 | 36,864 |

The empty arm opens the store, attaches a VM, checks the committed frontier and its two
earlier batches, then closes.
Its main file remained byte-identical and SQLite requested zero writes or syncs.
The full wake includes those same operations plus the delivery, publication, committed
output check and last close.
Neither arm recorded a pager spill.
Both sizes fetched one indexed key and one selected Map row.
Logical transfers for the full fulfilled and rejected wakes were 3,474 and 3,477 exact
slot records respectively, zero full slot pages and four extents.
The funded receipts remained 26,794,601 raw / 408 whole units for fulfillment and
28,550,089 raw / 435 whole units for rejection.

At one million values the fulfilled wake requested 125 main-file reads for 507,100 bytes
and 39 WAL writes for 78,312 bytes.
The rejected wake requested 127 main-file reads for 515,292 bytes and 41 WAL writes
for 82,432 bytes.
In both cases last close also requested a WAL read and a main-file write per dirty page.
The measured span includes three WAL sync requests and one main-file sync request.
These counts cover SQLite's pager and Unix VFS.
A fresh pager can read data already in the operating system cache, especially after
copying the seed. Physical device I/O and cold-device latency remain unmeasured.

## Measurements and controls

The release build used engine tree `62b5e93f6`, Rust 1.91.1 and bundled SQLite 3.45.0
on Darwin arm64.
The test bridge saves the already closed seed immediately before the ordinary fixture's
final probe, and adds an independent worker to the integration test executable.
The original test continues through its MemoryStore comparison and exhaustive audit.
Each control and observed worker opens an identical byte copy with one writer connection.
The instrumented build applies the [SQLite observer](../../../map/pager/cc.py) to the
bundled amalgamation. VM and adapter sources are identical in the two builds.
The worker checks both preceding batches, the new batch and the expected frontier.
The packet checks the receipt against the ordinary fixture and compares the two
successor publication records after normalizing the fresh commit token.

Each trace checks consecutive event numbers, the connection's at-close counter snapshot
and all retired pagers through last close.
The [raw windows](windows.tar.gz) contain the eight traces and eight control logs per
repetition, the public fixture output, binary and closed-seed digests, and the measured
counts per phase.
Independent preparations produced different seed hashes but identical counters in every phase.
Phase names in the JSON denote the immediately preceding marker.
For example, `validated` measures from predecessor verification until delivery returns,
and `delivered` covers publication until it returns.

## Reproduction

Use a repository with the pinned commit, initialized Moddable checkout, the four generated
XS bundles in `rust/endo/xsnap/src`, and cached release dependencies.
With this packet as the current directory, supply fresh output directories.

```sh
bash build.sh /path/to/repository /tmp/ih-m7-build
python3 -B run.py /tmp/ih-m7-first --build /tmp/ih-m7-build
python3 -B run.py /tmp/ih-m7-repeat --build /tmp/ih-m7-build
```

To verify the retained traces and recompute the phase and through-close counters:

```sh
out=$(mktemp -d)
tar -xzf windows.tar.gz -C "$out"
python3 -B run.py "$out/first"
python3 -B run.py "$out/repeat"
```
