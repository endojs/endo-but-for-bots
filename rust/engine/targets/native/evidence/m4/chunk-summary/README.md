# Generation-bound empty chunk summaries in native publication

The [integration tests](../../../../../../endo/tests/ironhorse_chunk_allocation.rs)
exercise reference publication with a one-entry Map and a fixed selected
payload.
The initializer retains 1 or 64 ordinary strings whose chunk records each
occupy one extent's worth of bytes.
Using strings keeps bulk buffer-header validation outside the comparison.
The delivery selects the same Map entry and first string and allocates the
same three-byte output buffer.

MemoryStore's resident oracle and reopened SQLite agree on the funded
receipt, the exact-fuel receipt, and the private replay's debit and dispatch
count.
A zero-fuel successor forces private reconstruction from the committed
bootstrap state.
The fixture also aborts the first funded result and reconstructs before the
exact-fuel run.
Publication rejects the old manifest as a summary identity.
The output after private replay is `07 0b 01` and the next cold reopen sees
the persisted count and selected value as `01 0b`.

The smaller and larger MemoryStore bootstraps write 3 and 66 chunk rows,
respectively.
The incremental publication writes one chunk row in both cases.
This row count covers the checkpoint batch. The [chunk-history probe](../chunk-history/README.md)
separately measures directory traversal.

## Missing and mismatched controls

The paired SQLite experiment uses 64 historical allocations and separate
closed histories.
Each starts with an admitted summary.
It leaves one intact, deletes one, and changes the stored epoch, token, or
chunk length separately in the others.
It checks summary admission before opening the delivery session.
All four fallback cases publish a valid summary in
their next generation.
The measured observation closes the SQLite connection after delivering and
discarding the private probe.
An independently reopened session then delivers again and commits the proof.

| Summary | Chunk rows from cold attachment through delivery | Logical chunk bytes | Raw receipt | Whole debit |
| --- | ---: | ---: | ---: | ---: |
| Valid | 4 | 223,858 | 4,557,905 | 69 |
| Missing | 68 | 4,418,162 | 4,557,905 | 69 |
| Mismatched epoch | 68 | 4,418,162 | 4,557,905 | 69 |
| Mismatched token | 68 | 4,418,162 | 4,557,905 | 69 |
| Mismatched length | 68 | 4,418,162 | 4,557,905 | 69 |

The difference is 64 chunk rows and 4 MiB of logical transfer.
SQLite's independent aggregate chunk-row counter agrees with its per-row
trace.
These counts include attachment, name checks and the selected allocation.
They exclude opening the database handle, publishing, and checking the
committed proof.
They count BLOB bytes returned through the chunk row reader.
SQLite pager requests, physical I/O and allocator activity are outside the
observation.

## Reproduction

Run with Rust 1.91.1, the offline Cargo cache, and the checkout's normal XS
build prerequisites.

```sh
set -o pipefail
RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked -p endo \
  --features native-delivery --test ironhorse_chunk_allocation \
  -- --nocapture --test-threads=1 > /tmp/chunk-summary.log 2>&1
awk '{ if (match($0, /case store=/)) print substr($0, RSTART);
       else if ($0 ~ /^(result |checkpoint )/) print; }' /tmp/chunk-summary.log \
  > /tmp/chunk-summary.txt
diff -u rust/engine/targets/native/evidence/m4/chunk-summary/observed.txt \
  /tmp/chunk-summary.txt
```
