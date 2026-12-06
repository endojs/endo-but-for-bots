# SQLite free-span lookup feasibility

A sparse size-prefix directory with subtree minimum addresses bounds the
number of candidate queries under a restrictive ceiling.
It saves substantial SQLite VM work when both size and address orderings
have thousands of rejected groups.
A simpler per-size minimum table wins the measured narrow-request and
large-tie cases, and costs fewer writes on the measured updates.
This experiment compares representations. It does not select a format.

## Query and baselines

The [fixture](probe.py) runs native SQLite through Python's `sqlite3` on
temporary disk databases.
Every implementation has the same canonical `(size,address)` table and
reverse ordering `(address,size)`.
The first SQL baseline searches these indexes directly.
The second also materializes the lowest address for each distinct size,
with its own address ordering.
For each SQL baseline the probe records the planner's automatic choice and
the forced size-first and address-first queries.
All implementations search the exact size first and then the legal suffix
starting four bytes above the requested total.
The tables below show the cheapest observed SQL plan per case, with the
individual plans retained in the observation stream.

The prefix directory uses a sparse binary tree over unsigned 32-bit sizes.
The leaf for size `s` is stored at `2^32 + s`.
An internal node stores the lowest address reachable in its subtree.
The lookup checks the exact-size leaf, decomposes the legal suffix into
ordered disjoint prefixes, and descends the first prefix whose minimum
fits the address ceiling.
The leftmost fitting child yields the smallest size, and its leaf
minimum yields the lowest address.
The prototype needs at most 66 point SQL statements for one lookup,
including the exact check, prefix tests, descent and final leaf read.
This is a SQL statement bound. SQLite's B-tree page visits per statement
are outside that count.

A committed minimum is useful for rejection only when its input set is
complete.
A production reader needs a pinned generation for the entire multi-query
lookup and must verify the chosen canonical marker before reuse.
The fixture has a single writer and no interposed mutation.
It compares every result to exhaustive eligible-span ordering and checks
every persisted synopsis and directory against a fresh rebuild following
each committed edit.

## Geometry

The adversarial fixtures have 32, 512, 4,096 or 8,192 distinct smaller
candidate sizes placed above the allowed address and a larger fitting
pair at lower addresses.
A miss lowers the ceiling enough to exclude the larger pair as well.
Low-address decoys make the address-first arm consider size-ineligible
records.
The narrow fixture repeats two decoy sizes, so a per-size minimum
collapses them.
The wide fixture varies their sizes to make the per-size table face the
same ordering conflict.
The narrow 13-byte and 14-byte requests exercise the one-, two-, and
three-byte gaps and still choose spans with a legal four-byte remainder.
A separate fixture puts 65,536 equal-size spans at distinct addresses.
It checks the cheapest legal larger span when all ties are above the
ceiling, the lowest tie when unrestricted, and the next tie after removal.

The oracle validates that intervals are nonoverlapping, encoded spans
are at least eight bytes, and the address use stays within 512 MiB.
Even without gaps, `D` distinct sizes require at least
`8 + 9 + ... + (7 + D) = D(D + 15)/2` bytes.
This gives upper bounds of 92,674 distinct sizes in the unsigned 32-bit
geometry and 32,760 at 512 MiB.
These are bounds on distinct sizes. Equal-size spans can still number
in the millions.

## Observations

The main tables use Homebrew SQLite 3.54.1.
The [bundled run](observed-bundled.tsv.gz) below uses Endo's locked
`libsqlite3-sys` 0.28.0 archive, which contains SQLite 3.45.0.
The probe uses 4 KiB pages, WAL, FULL synchronous mode and disabled
automatic checkpointing.
The summary columns below count SQLite VM instructions as
seen by a one-instruction progress callback.

| Case | Direct SQL steps | Per-size SQL steps | Prefix steps | Prefix point statements |
| --- | ---: | ---: | ---: | ---: |
| Narrow hit, 8,192 groups | 24,615 | 52 | 221 | 25 |
| Narrow miss, 8,192 groups | 24,609 | 35 | 223 | 29 |
| Wide hit, 8,192 groups | 24,615 | 24,605 | 239 | 27 |
| Wide miss, 8,192 groups | 24,609 | 24,599 | 225 | 29 |
| Wide open ceiling, 8,192 groups | 33 | 26 | 43 | 5 |
| All 65,536 ties ceiling-rejected, larger fit | 49 | 36 | 79 | 9 |
| Lowest of 65,536 ties | 37 | 28 | 61 | 7 |

The split removes the minimum address at a size and introduces a remainder
at a different size.
A change of minimum updates ancestors until one already has the correct
minimum.
A remove or insert at a nonminimum address leaves the directory unchanged.
A coalesce combines two old rows and a separating ordinary block into one
new span in the modeled edit.

| Wide update, 8,192 groups | Direct SQL VM steps / rows changed | Per-size SQL VM steps / rows changed | Prefix VM steps / rows changed |
| --- | ---: | ---: | ---: |
| Split minimum | 50 / 2 | 152 / 4 | 1,293 / 21 |
| Coalesce | 69 / 3 | 201 / 6 | 650 / 11 |

The same wide split grew the respective WAL files by 12,360, 45,320 and
119,480 bytes.
Those are file-size differences with auto-checkpointing disabled. They
do not measure SQLite VFS requests or storage-device writes.
After the edit series, logical database page counts were 113, 233 and 237.
The prefix's initialized auxiliary directory had 32,805 rows and the
per-size relation had 16,385 rows at this scale.

Across 637 query observations, the most auxiliary point statements used
by the prefix lookup was 30.
The [compressed observations](observed.tsv.gz) include bulk load,
queries, query plans, successful update transactions, and post-update
queries.
`statements` counts statement executions including individual batch
inserts.
`returned_rows` counts result records returned to the caller.
`aux_read_statements` counts auxiliary SQL statements, so recomputing
one parent minimum counts once even though it can inspect two children.
The write columns count logical table rows, independent of index-page
updates.
`directory_size` and `directory_writes` apply to whichever auxiliary
structure the method uses.
Measurement excludes cold physical I/O, cache misses, VFS calls,
allocator memory, filesystem sync cost, crash recovery and elapsed time.

### Endo's bundled SQLite build

The [macOS reproducer](reproduce-bundled.sh) force-loads the existing Cargo
release archive into a scratch dylib for Homebrew Python 3.15.
It scopes the library override to the fixture process.
That process verifies the exact source ID and every SQLite compile option
against a small C program linked directly to the same archive.
The archived [build identification](bundled.sqlite-build.txt) records
the options, Cargo features and archive digest.

The bundled and Homebrew runs matched every selection and auxiliary query
count across all 763 measurement rows.
The wide 8,192-group hit and miss still take 239 and 225 prefix VM steps,
versus 24,605 and 24,599 for the best per-size SQL plans.
Direct SQL takes 24,621 and 24,618 bundled VM steps.
In the wide split, the bundled counts for direct SQL, per-size SQL and
prefix are 48, 149 and 1,276 VM steps, respectively.
The changed-row counts, wide split WAL growth, and logical database
page counts match the Homebrew run.

## Implementation boundary

Keep the empty-index shortcut and historical checked BLOC discovery
available.
If a bounded nonempty index is needed, retain the per-size relation as a
comparison candidate.
A prefix tree is a credible bounded lookup design, and its measured split
cost makes a packed or batched representation worth evaluating before
selecting a storage format.
An ordinary narrow request and a high multiplicity of equal-size spans do
not, by themselves, justify the additional directory.

A next implementation must establish complete same-generation metadata,
pin it through capacity checks and allocation, and bind canonical edits
and index updates to the publication transaction.
The prototype's SQL tables do not prove completeness against real BLOC
bytes.
WAL growth in successful edits does not qualify interrupted commits or
private replay.
Use the
[persistent-index qualification](../../../../../../spec/registries/native-chunk-free-spans.md)
for corruption and lifecycle controls, and measure physical I/O through the
actual native publication path before proposing a format.

## Reproduction

The probe creates temporary databases and removes them on exit.

```sh
python3 -B probe.py > /tmp/chunk-span-prefix.tsv
gzip -dc observed.tsv.gz > /tmp/chunk-span-prefix-observed.tsv
diff -u /tmp/chunk-span-prefix-observed.tsv /tmp/chunk-span-prefix.tsv
```

For the bundled comparison, use the bundled archive produced by a release
build of Endo and a Homebrew Python linked to `libsqlite3.dylib`.

```sh
./reproduce-bundled.sh /path/to/libsqlite3.a /tmp/chunk-span-bundled.tsv python3.15
gzip -dc observed-bundled.tsv.gz > /tmp/chunk-span-bundled-observed.tsv
diff -u /tmp/chunk-span-bundled-observed.tsv /tmp/chunk-span-bundled.tsv
```
