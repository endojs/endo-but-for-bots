---
id: map-order-records
kind: registry
depends: [script-map-iteration, heap-point-records, map-order-index]
affects: [MAP-INDEX-1, MAP-WRITE-1, MAP-ITERATION-1, MAP-STATE-1, HEAP-RECORDS-1]
---

# Indexed Map checkpoint records

The [Indexed Map development profile](script-map-profile.md) selects this record layout
at a fresh administrative safe point.
Profiles through 6 retain their Map records.
A format 6 checkpoint opens with its original profile and no index rebuild.
Admission requires the profile's separate artifact, checkpoint, manifest and work schedule
entries and the integration checks below.

## Current range

The Map wrapper contains live size, next ordinal and the current generation's first ordinal.
Each field is unsigned 64-bit big-endian.
A fresh Map starts with all fields zero.
The current ordinal interval is half-open, from the first ordinal up to the next ordinal.
Size is at most the interval length.
Next ordinal advances only on insertion of an absent key.
Insertion fails through the storage or resource channel if advancing it would overflow.

The first ordinal also namespaces all three index record families.
Clear on a nonempty Map sets live size to zero and first ordinal to next ordinal,
retiring the entire old namespace.
The new empty namespace contains no entries or masks.
Clear on an empty Map can leave metadata as is.
A namespace retired by a nonempty clear cannot be made current again.
Old key records, order positions and masks can be reclaimed under the storage
resource and snapshot contracts without tracing their key or value bodies.
Active cursors retain ordinals across this transition.
A completed iterator has no source Map edge.

## Record encoding

Numbers and order follow the [point records](heap-point-records.md).
The new Map wrapper uses kind byte `02`, followed by size, next ordinal and first ordinal,
in that order.
Legacy Map metadata has exactly its original representation and is admitted only by
the earlier profiles.
The table shows the new profile's Heap point keys in order of concatenation.

| Hex prefix | Key suffix | Contents |
| --- | --- | --- |
| `03` | Map identity, first ordinal, canonical key Value | Entry ordinal u64 followed by value Value |
| `04` | Map identity, first ordinal, entry ordinal | Canonical key Value |
| `12` | Map identity, first ordinal, depth u8, radix prefix u64 | Nonzero live-child mask u16 |

The root has depth zero and radix prefix zero.
The remaining prefixes use an unshifted integer for the high digits specified by the
[order index unit](../nodes/map-order-index.md).
Mask reads have a two-byte limit and require exactly two bytes when present.
Entry and order reads use the profile's bounded canonical Value limits.
An accessed entry ordinal must be within the current interval.
A selected ordinal must be within the same interval.
It requires its order record and a canonical key Value.
A key uses exactly the Value bytes derived for point lookup, with both signs of zero
encoded as positive zero. An intrinsic with a compact Native selector uses that
selector as a key. Other intrinsics, including `Iterator`, use their manifest names.
Reject an alternate encoding in a selected order key even if it is admitted as an
ordinary Value.
Value and entry iteration also require the corresponding point entry, which must name
the same ordinal.
Keys iteration reads neither the point entry nor the value body.
Returning a reference does not read its object body.

A point operation derives one key in the current namespace from wrapper metadata.
Get, has and size read no order points or masks, including after clear.
Replacement preserves the ordinal and updates only its entry.
Insertion and deletion stage the wrapper, key entry, ordinal record and changed masks together.
On deletion, the selected order record must name the key being deleted.
The resulting root must be empty exactly when the decremented live size is zero.
Check both facts using the records and edits on the deletion path before staging changes.
Missing or malformed records on a required path fail through the engine or storage channel.
The validation is local to records used, with no index-wide integrity scan.

To select a successor from a cursor, search the current generation using the order unit.
Search starting at the greater of the cursor's next ordinal and the current first ordinal.
An iterator creation reads no masks.
Each active next or forEach successor selection makes at most 31 mask reads and at most
one selected order record and one selected point entry.
No persistent scan cursor or prior key is needed to cross a retired generation.
A replacement performs no mask reads or writes.
An insertion or deletion reads and changes at most 16 masks.
Retiring a generation changes only the Map wrapper in the guest operation.
Charge the work specified in the profile even if no order records are read or written for clear.

## Map Iterator records

In Heap space the object metadata point has prefix `01` followed by the iterator ID.
Its value consists of object kind byte `0b` followed by the iteration kind.
Kind bytes `00`, `01` and `02` designate keys, values and entries respectively.
Ordinary properties and any prototype overrides use the normal Heap points.
The default prototype is the manifest's `MapIteratorPrototype`.

The cursor point has prefix `13` followed by the same iterator ID.
A completed cursor consists of byte `00` alone and has no source Map edge.
An active cursor consists of byte `01`, the next ordinal to consider as u64, and the
source Map's nonzero object identity as u64.
Both fields are unsigned big-endian.
Read at most 17 bytes and require the exact length for the state tag.
An active cursor must refer to a branded Map and its next ordinal cannot exceed the
Map's allocation frontier.
A missing or malformed cursor or source fails through the engine or storage channel
before dependent guest work.
Formats through 6 reject the Map Iterator object kind.

A fresh active cursor starts at ordinal zero.
A successful selection of ordinal `p` advances the cursor to `p + 1`.
The Map's insertion overflow rule ensures this addition fits in u64.
When the cursor is below the current namespace's first ordinal, selection starts at
that first ordinal without accessing the retired namespace.
A step with no live successor replaces the cursor with the completed form.
The completed form stays exhausted without further reads of the source Map.
Stage cursor changes and allocations under the current delivery's rollback boundary.

## Integration checks

| Probe | Expected observation |
| --- | --- |
| Open the existing format 6 artifacts and checkpoints, including the million-entry hit and miss fixtures. | Prior guest behavior, work counters and formats remain valid. Opening reads no new index records. |
| Populate a million-entry Map with object values under the new profile and reopen the checkpoint in a fresh process. Perform the existing cold hit and miss probes in separate runs. | The existing wake thresholds hold. No mask or order points are read. The hit returns only the selected object body, and the miss reads no value body. |
| Compare a cold keys step before a million deleted positions with one before an adjacent successor and one with only a deleted suffix. Keep a one-entry survivor where applicable. | Every attempt reads at most 31 masks and one order point. It reads no point entries or unrelated bodies. Equivalent logical successes have equal scheduled fuel. An exhausted attempt with a deleted suffix has the same scheduled fuel as an ordinary exhaustion. |
| Advance an iterator, clear its Map, reinsert an old key, and reopen with both objects retained. Repeat with the clear and reinsertion staged in an earlier quiescent delivery. | Point reads see current membership and size. The iterator finds the reinsertion. No lookup or iteration reads old namespaces. |
| Mutate size, key entry, ordinal and masks in one delivery, then fail later in that delivery. Retry while earlier quiescent changes are staged. | The prior group view is restored across all record families and iterator state. The retry selects the original next position exactly once. |
| Interrupt store reads on a constrained work budget during an index path or selected point entry. Inject a malformed mask and a selected entry with an inconsistent ordinal in separate runs. | Waiting preserves the work and cursor result of the reference run. Corruption is a delivery failure and publishes no guest result, heap update or effect. |

### Native bound Map lookup on profile 52

Seed separate profile 52 checkpoints with 1,024 and 1,000,000 distinct object keys
and object values, retaining a bound `Map.prototype.get` and the middle key.
In a fresh process for each checkpoint, perform one lookup, access the selected
value's marker, and publish the output.
Observe the published head and output batch before taking the adapter counters.
Both sizes must return the seeded identity and marker, use the same logical point
work and guest fuel, and produce zero SQLite full-scan steps in lookup and publication.
Each lookup must read exactly one membership point with no order or mask reads and
no unrelated object body reads.
Logical point work and SQLite adapter counters quantify returned records and bytes.
The optional SQLite page probe measures pager acquisitions and VFS reads separately.

The optimized native fixture on Darwin arm64 with Rust 1.91.1 recorded the following
through commit and the published head and output reads.

| Object keys | SQLite checkpoint bytes | Logical point reads | Logical read bytes | SQLite records read | SQLite read bytes | Fuel |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 610,304 | 134 | 7,143 | 117 | 7,371 | 68 |
| 1,000,000 | 515,002,368 | 134 | 7,143 | 117 | 7,371 | 68 |

The test pins the logical and adapter read counters and fuel at both sizes to catch a
regression that equally affects both checkpoints.
Both recorded 36 SQLite records written (4,766 bytes), 8,809 VM steps, and zero
adapter full-scan steps for lookup and publication.
The separate RegExp schema catalog check contributed 876 VM steps and reported
156 catalog full-scan steps at each size.
The checkpoint sizes describe whole files, while the byte counters describe record
payloads crossing their respective measurement boundaries.

The independent SQLite probe checked collection-scoped acquisitions from cold open
through connection close against the provisional [cold-read ceilings](../decisions/cold-read-budget.md).
Acquisitions include cache hits and do not represent device reads.
The scoped byte charge includes page sizes and instrumented work inside pages.

| Object keys | Acquisitions / ceiling | Scoped byte charge |
| ---: | ---: | ---: |
| 1,024 | 36 / 48 | 149,535 |
| 1,000,000 | 41 / 84 | 171,112 |

Both counts include 25 mixed acquisitions and had no additional independently
attributed collection pages.
Run the independent probe from the workspace root.

```sh
CARGO_PROFILE_TEST_OPT_LEVEL=2 CARGO_PROFILE_TEST_DEBUG=1 CARGO_INCREMENTAL=0 \
  python3 rust/pigiron/tests/support/sqlite-page-probe.py \
  cold_bound_object_map_profile52_at_two_scales --exact
```

### Native bound Map lookup on profile 55

The profile 55 control persists the bound `Map.prototype.get` and the middle
object key, then reopens each checkpoint in a fresh native process.
Both scales returned the independently recorded value identity and marker.
Each wake read one Map membership point and examined only the selected value body.
The observer verified zero unrelated value body reads and zero collection writes.

On Darwin arm64 with Rust 1.91.1, the previous optimized run recorded:

| Object keys | SQLite checkpoint bytes | Logical point reads | Logical read bytes | SQLite records read | SQLite read bytes | Guest credits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 610,304 | 134 | 7,143 | 117 | 7,371 | 68 |
| 1,000,000 | 512,913,408 | 134 | 7,143 | 117 | 7,371 | 68 |

Both wakes wrote 36 SQLite records (4,766 bytes) and used 8,809 adapter VM steps
with zero adapter full-scan steps through publication and reading the output batch.
The separate RegExp schema catalog check used 24 statements, 876 VM steps and 156
catalog full-scan steps at both sizes.

```sh
cargo test --release --locked -p pigiron --features native-sqlite --test vat_wake \
  cold_bound_object_map_profile55_at_two_scales -- --exact --nocapture
```

### Native bound Map lookup on profile 56

Use the same object-key seeds at 1,024 and 1,000,000 entries for profile 56.
Each wake runs in a fresh process with the saved bound `Map.prototype.get` and the same
retained middle-key role.
Compare the independently recorded marker and value identity, the logical and SQLite
foreground counters, and guest credits across both scales.
After the wake measurements end, read the selected marker under the exact committed head
and verify its descriptor owner using the bounded projection reader.
Compare native proof and point counters across scales separately from the foreground wake.

The release fixture on Darwin arm64 with Rust 1.91.1 recorded the following through
publication and reading the output batch.

| Object keys | SQLite checkpoint bytes | Logical point reads | Logical read bytes | SQLite records read | SQLite read bytes | Guest credits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 618,496 | 134 | 7,143 | 117 | 7,371 | 68 |
| 1,000,000 | 526,569,472 | 134 | 7,143 | 117 | 7,371 | 68 |

Each wake read one Map membership record and the selected object body, with zero unrelated
value bodies read and zero collection writes.
Both wakes wrote 36 SQLite records totaling 4,766 bytes and used 9,349 SQLite VM steps with
zero adapter full-scan steps.
The separately tracked RegExp schema check used 24 statements, 1,332 VM steps and 156 catalog
full-scan steps at each size.

The offline checks saw the following identical work at both scales.

| Exact-head check | Record operations | Logical bytes | SQLite VM steps | Catalog full-scan steps |
| --- | ---: | ---: | ---: | ---: |
| Read the selected marker point | 9 | 25,884 | 315 | 26 |
| Read the marker and verify its descriptor owner | 12 | 25,945 | 332 | 26 |

The two checks recorded zero checkpoint full-scan steps, sorts and automatic-index inserts.
The profile 55 control rerun on the same build matched all foreground and offline counters
above, including the separately tracked schema work.
Its checkpoint file sizes remained 610,304 and 512,913,408 bytes.
These foreground and offline figures report adapter work.
The optional probe can measure pager acquisitions separately.

```sh
cargo test --release --locked -p pigiron --features native-sqlite --test vat_wake \
  cold_bound_object_map_current_profile_at_two_scales -- --exact --nocapture
```

### Native bound Map lookup on profile 57

The release fixture on Darwin arm64 with Rust 1.91.1 used the normal Rust SQLite adapter.
Each fresh process invoked the persisted, bound `Map.prototype.get` on the retained
middle object key, published the output, and checked the selected object's identity and marker.
These measurements cover foreground adapter work through publication and output readback.

| Object keys | SQLite checkpoint bytes | Logical point reads | Logical read bytes | SQLite records read | SQLite read bytes | Guest credits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 618,496 | 134 | 7,143 | 117 | 7,371 | 68 |
| 1,000,000 | 531,415,040 | 134 | 7,143 | 117 | 7,371 | 68 |

Both wakes read one Map membership record and the selected object body.
They read zero unrelated value bodies and made zero collection writes.
Each wake wrote 36 SQLite records totaling 4,766 bytes and used 9,349 SQLite VM steps
with zero adapter full-scan steps.
The separately tracked RegExp schema check used 24 statements, 1,332 VM steps, and 156
catalog full-scan steps at each size.

```sh
cargo test --release --locked -p pigiron --features native-sqlite --test vat_wake \
  cold_bound_object_map_profile57_at_two_scales -- --exact --nocapture
```

### Native bound Map lookup on profile 58

The release fixture on Darwin arm64 with Rust 1.91.1 used the normal Rust SQLite adapter.
Each fresh process invoked the persisted, bound `Map.prototype.get` on the retained
middle object key and checked the published result against the selected object's identity
and marker.
The measurements cover foreground adapter work through publication and output readback.

| Object keys | SQLite checkpoint bytes | Logical point reads | Logical read bytes | SQLite records read | SQLite read bytes | Guest credits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 622,592 | 134 | 7,143 | 117 | 7,371 | 68 |
| 1,000,000 | 523,747,328 | 134 | 7,143 | 117 | 7,371 | 68 |

Both wakes read one Map membership record and the selected object body.
They read zero unrelated value bodies and made zero collection writes.
Each wake wrote 36 SQLite records totaling 4,766 bytes and used 9,349 SQLite VM steps
with zero adapter full-scan steps.
The separate RegExp schema check used 24 statements, 1,332 VM steps, and 156 catalog
full-scan steps at both sizes.

```sh
cargo test --release --locked -p pigiron --features native-sqlite,conformance-cli \
  --test vat_wake cold_bound_object_map_profile58_at_two_scales -- --exact --nocapture
```

### Native bound Map lookup on profile 59

A fresh native SQLite process looked up an object value by object key through the
persisted bound `Map.prototype.get`.
The 1,024-entry and 1,000,000-entry cases used identical work under
`pigiron-script-work-59`.
Both consumed 68 credits and 134 logical point reads (7,143 bytes).
The native adapter returned 117 records (7,371 bytes) and wrote 36 records (4,766 bytes).
The fixture measured 9,349 SQLite VM steps, zero foreground full-scan steps, zero
unrelated object bodies and zero collection writes.
The checkpoint files were 606,208 and 522,444,800 bytes respectively.
Reproduce with the profile 58 command above using
`cold_bound_object_map_profile59_at_two_scales`.

### Native bound Map lookup on profile 60

The cold SQLite lookup used 68 credits and 134 logical point reads (7,143 bytes)
for both a 1,024-entry Map and a 1,000,000-entry Map.
Their checkpoints occupied 618,496 bytes and 526,807,040 bytes respectively.
Both lookups read only the requested entry, returned 117 SQLite records (7,371 bytes)
and wrote 36 records (4,766 bytes) to publish the delivery.
Both ran 9,349 SQLite VM steps with zero foreground full-scan steps.
The separate schema check used 24 statements, 1,332 VM steps and 156 catalog
full-scan steps for each size.
Reproduce with the profile 58 command above using
`cold_bound_object_map_profile60_at_two_scales`.

### Native bound Map lookup on profile 61

The cold native SQLite lookup returned the requested object from both a 1,024-entry
Map and a 1,000,000-entry Map using 68 credits and 134 logical reads (7,143 bytes).
The checkpoints were 610,304 and 530,702,336 bytes.
At both sizes the adapter returned 117 records (7,371 bytes) and wrote 36 records
(4,766 bytes) to publish the delivery, with 9,349 SQLite VM steps and zero foreground
full-scan steps. The separate schema check used 24 statements and 1,332 SQLite
VM steps, including 156 catalog full-scan steps.
Reproduce with the profile 58 command above using
`cold_bound_object_map_profile61_at_two_scales`.

### Native bound Map lookup on development profile 62

After reopening a SQLite checkpoint, a guest looked up an object through its persisted
bound `Map.prototype.get` and published a syscall containing that object's marker.
Both the 1,024-entry and million-entry Maps required one entry read, 155 logical point
reads (7,352 bytes) in total, and 68 fuel credits.
No unrelated value body was read.
The trace includes 25 bounded object-header probes for dispatch and charges the full
borrowed record to each probe.
The SQLite adapter returned 138 records (7,543 bytes) and wrote 36 records (4,766 bytes)
at both sizes, with 9,706 VM steps and zero foreground full-scan steps.
Separate schema checks used 24 statements, 1,332 VM steps, and 156 catalog full-scan steps.
Reproduce with the profile 58 command above using
`cold_bound_object_map_profile62_at_two_scales`.

### Native bound Map lookup on development profile 63

Each fresh SQLite process used the persisted bound `Map.prototype.get` on the retained
middle object key and verified the selected value's identity and published marker.
The normal ObjectEnumeration63 compartment returned one membership record and the selected
object, with zero unrelated value bodies, order records, or collection writes.

| Object keys | SQLite checkpoint bytes | Logical point reads | Logical read bytes | SQLite records read | SQLite read bytes | Guest credits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 606,208 | 155 | 7,352 | 138 | 7,543 | 68 |
| 1,000,000 | 526,155,776 | 155 | 7,352 | 138 | 7,543 | 68 |

The logical trace includes 25 bounded object-header probes charged at 283 borrowed bytes.
The adapter totals count SQLite records through publication and syscall readback.
Both sizes wrote 35 SQLite records (4,759 bytes) and used 9,647 VM steps with zero
foreground full-scan steps.
The separate RegExp schema check used 24 statements, 1,332 VM steps, and 156 catalog
full-scan steps at both sizes.
The unoptimized Darwin arm64 test harness with Rust 1.91.1 reported 0.02 seconds for each
fresh lookup subprocess's test body, including open, publication, readback and close.
The parent test including fixture creation took 399.67 seconds.

```sh
cargo test --locked -p pigiron --features native-sqlite,conformance-cli \
  --test vat_wake cold_bound_object_map_profile63_at_two_scales -- --exact --nocapture
```

### Native bound Map lookup on development profile 64

A cold SQLite process looked up an object by its persistent object key in Maps of
1,024 and 1,000,000 entries.
Both lookups performed **155 logical reads (7,352 bytes) and used 68 credits**.
Each accessed exactly one entry and left unrelated key and value bodies unread.
Both runs read 138 SQLite records (7,543 bytes), wrote 35 (4,759 bytes), and
took 9,647 SQLite VM steps with zero foreground full-scan steps.
The separate schema check used 24 statements, 1,332 VM steps and 156 catalog
full-scan steps at both sizes.
The main database files at reopen were 602,112 and 525,541,376 bytes, respectively.
Run the profile 63 command above with `--release` and the test name
`cold_bound_object_map_profile64_at_two_scales`.

On profile 65 the same native test again read exactly one Map entry at both sizes.
Each delivery used 155 logical reads (7,352 bytes), 138 SQLite records read (7,543 bytes), 35 written
(4,759 bytes), 9,647 SQLite VM steps, zero foreground full-scan steps and 68 credits.
Run `cold_bound_object_map_profile65_at_two_scales` with the flags above.

### Native bound Map lookup on development profile 66

Fresh SQLite processes used a persisted bound `Map.prototype.get` and verified
the selected object's identity and published marker at both fixture sizes.
Each lookup read one Map entry without reading unrelated key or value bodies,
scanning order records, or writing collection records.

| Object keys | SQLite checkpoint bytes | Logical point reads | Logical read bytes | SQLite records read | SQLite read bytes | Guest credits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 602,112 | 155 | 7,352 | 138 | 7,543 | 68 |
| 1,000,000 | 521,625,600 | 155 | 7,352 | 138 | 7,543 | 68 |

At both sizes the adapter wrote 35 SQLite records (4,759 bytes) through
publication and readback.
Both runs used 9,647 SQLite VM steps with zero foreground full-scan steps.
The separate RegExp schema check used 24 statements, 1,332 VM steps and 156
catalog full-scan steps at both sizes.
On an optimized Darwin arm64 build with Rust 1.91.1, each lookup subprocess's
test body took 0.01 s, and the parent test including seeding took 119.92 s.

```sh
cargo +1.91.1 test --release --locked -p pigiron \
  --features native-sqlite,conformance-cli,checkpoint-transfer --test vat_wake \
  cold_bound_object_map_profile66_at_two_scales -- --exact --nocapture
```

### Native bound Map lookup on development profile 67

A fresh Rust process reopened a layout-4 SQLite checkpoint and called a persisted
bound `Map.prototype.get` with an object key.
The lookup returned the selected object's original identity and marker at both sizes.

| Object keys | Checkpoint bytes | Logical reads | Logical bytes | SQLite records read | SQLite bytes read | Guest credits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 614,400 | 155 | 7,352 | 138 | 7,543 | 68 |
| 1,000,000 | 521,940,992 | 155 | 7,352 | 138 | 7,543 | 68 |

Both runs wrote 35 SQLite records (4,759 bytes) through publication and readback.
Foreground SQLite work was 10,040 VM steps with zero full-scan steps.
The separate fixed schema check used 24 statements, 1,500 VM steps and 204
schema-catalog full-scan steps.
Run the native command above with `cold_bound_object_map_profile67_at_two_scales`.
