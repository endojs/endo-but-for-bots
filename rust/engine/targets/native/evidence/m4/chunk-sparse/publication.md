# Eight-byte updates through a published buffer

The [native fixture](../../../../../../endo/tests/ironhorse_sparse_view.rs) places two
Uint8Array aliases and a DataView over the last eight bytes of a 1 MiB or 100 MiB buffer.
It retains separate nonzero values at the beginning and in the middle of the buffer.
A guest delivery hardens one short view, updates the backing through the other views
and emits the eight bytes.
The consumer aborts the first attempt, replays after a later fuel refusal, publishes,
closes the store and reads the aliases again.
A separate delivery checks the interior bytes after the measured interval.

| Operation including attachment | Dense 1 MiB, all / interior reads | Sparse 1 MiB, all / interior reads | Sparse 100 MiB, all / interior reads |
| --- | ---: | ---: | ---: |
| Modify, then abort | 22 / 15 | 7 / 0 | 7 / 0 |
| Modify, refuse the next delivery, replay and publish | 38 / 30 | 8 / 0 | 8 / 0 |
| Reopen, read the aliases and publish | 19 / 15 | 4 / 0 | 4 / 0 |

The counts include repeated logical requests to the SQLite adapter.
The fixture derives the interior extent IDs independently from the committed buffer
record before the measured attachment.
SQLite pager misses, OS reads and wall time require separate measurements.
At both sizes the sparse memory and SQLite stores emitted `11 12 10 20 30 40 17 18`
in hexadecimal and charged 3,311,673 raw units for the update and 2,606,384 for the read.
The one-million-entry Map lookup has its own native matrix.

The executable baseline uses revision `1dee1e7e6` with this fixture added.
It fails the first interior-read assertion.
For the diagnostic run, removing that assertion alone allowed all three 1 MiB counts
to be recorded.
At 100 MiB the historical implementation exceeded the publication write-set limit on
the memory store before reaching the SQLite arm.
The sparse revision `29a8e179f` passes the unchanged assertion and publishes under
the existing write limit.

## What allocates

Scalar DataView and TypedArray reads copy the selected bytes into an eight-byte local
array. Output and overlap-sensitive bulk copies stream the selected range into their
destination after faulting the needed rows.
A Rust caller requesting one contiguous immutable slice across separately stored rows
gets a contiguous copy of its selected range.
The legacy contiguous mutable borrow can join the rows it touches.
Evicting a clean row from such a span separates the remaining rows, and a live read guard
on a different row can retain the previous allocation until that guard drops.
Full-range consumers and explicit compaction have separate costs from the short guest
operation measured here.

```sh
RUST_MIN_STACK=33554432 cargo +1.91.1 test --release --offline --locked -p endo \
  --features native-delivery --test ironhorse_sparse_view -- \
  --ignored --exact sparse_short_views_replay_and_reopen --show-output
```
