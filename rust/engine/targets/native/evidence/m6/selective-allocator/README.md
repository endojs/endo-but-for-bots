# Selective allocator wake on native SQLite

The [trial](../../../../../spec/registries/native-selective-free-inventory.md) measures
the first delivery after clearing a large Map and collecting the former keys.
It complements the [live million-entry Map check](../large-collection/README.md).
SQLite's normal A1 delivery path restores the free inventory selectively when its
generation marker matches the manifest. Removing the marker from a closed copy gives
the eager comparison with the same heap, bytecode, guest fuel and ordered outputs.

## Fresh processes

The parent seeds and closes SQLite. Each child opens one copy, looks up the surviving
Map entry, publishes, checks the authoritative output and closes. The child receives
the path, population parameter and expected marker. It never reads the inventory for
test bookkeeping. The release run returned one Map row, published tag 19 and byte 27,
and used 1,754,425 raw guest fuel units (26 whole) in each case.

| Initial Map population | Free IDs after collection | Eager ordered segments / bytes | Selective ordered segments / bytes | Selective point membership queries |
| ---: | ---: | ---: | ---: | ---: |
| 4,097 | 16,403 | 5 / 65,612 | 0 / 0 | 5,067 |
| 1,000,000 | 4,000,015 | 977 / 16,000,060 | 0 / 0 | 5,067 |

In the initial fresh-process run, peak RSS on the million-entry history was 14,827,520
bytes with selective restore and 85,409,792 bytes with eager restore. These are process
high-water marks from the OS, including compilation of the catalog and SQLite startup.
The small-history values were 14,909,440 and 15,286,272 bytes, respectively.
The qualification run at `e8242a1f0` observed 14,581,760 and 111,968,256 bytes on the
million-entry history. The independent runs illustrate the variability of process RSS.
OS file-cache contents and storage-device work are uncontrolled. The segment bytes in
the table count packed payload transferred to Rust. They exclude pager and WAL traffic.
The [initial runs](initial-measurements.tar.xz) retain the paired readings.

The [native qualification archive](native-gates.tar.xz) contains the run at
`746bb8abe`, its exact source fingerprints, individual logs and replayed verdicts.
All 182 Map, heap and collection checks, 127 delivery checks and three pilot
checks passed. The snapshot suite passed 759 with 22 ignored and SQLite passed
164 with seven ignored. The native workflow passed 50 tests and the separate literal
artifact gate verified all 81 independent verdicts. The fresh-process million-entry
point in this release run used 15,187,968 bytes peak RSS with selective restore and
111,788,032 bytes with eager restore.

## Allocation, replay and collection

The second large fixture uses 1,000,445 entries and leaves 4,001,795 free IDs. Three
remain in the last segment. Allocating five slots requires this tail and one complete
4,096-ID predecessor. Selective restore reads exactly 16,396 packed bytes and checks
4,099 membership rows. Both copies give the next Map slot 4,005,010 and preserve
the complete remaining ordered prefix. Rejecting a subsequent delivery and replaying
the private prefix reads the same two segments again, for 32,792 bytes total.
An explicit full collection reads all 978 segments. Its guest receipt and the
resulting inventory agree with eager restore.

Width, range, duplicated IDs, free Map owners, absent and stale markers and process
exit on either side of publication have separate controls. An explicit SQLite
inventory audit checks the whole projection, including rows beyond the declared
segments. The allocator-only stream comparison checks canonical bytes and slot reuse.
The general indexed Map catalog retains its existing export restrictions.

## Remaining work

Fixed restoration work includes 1,047 slot records. A separate trace found that all
5,067 membership queries occurred on attachment, before guest execution. They referred
to 1,757 distinct slot IDs in 14 aligned groups of 256. An [isolated replay of those
queries](membership-trace.tar.xz) reduced 65,871 SQLite instruction steps to 22,841
with a 2,048-entry point cache. Sixteen 256-slot windows required 14 queries and
1,507 steps on the million-entry history, transferring 271 neighboring IDs.
This replay measured the queries separately from VM startup. Test the range reader on
scattered roots and densely free neighborhoods before selecting it for production.
Physical I/O and the full release wake budgets remain open.

Run the [native consumer witnesses](../../../../../../endo/tests/ironhorse_allocator_collection/selective.rs)
from the repository root with the pinned Rust toolchain.

```sh
RUST_MIN_STACK=33554432 cargo +1.91.1 test --locked --offline --release -p endo \
  --features native-delivery --test ironhorse_allocator_collection \
  selective:: -- --include-ignored --nocapture --test-threads=1
```
