# Cold Map wake after Array-filled construction

The M4A1 SQLite reader woke the same retained closure through one Map key at three sizes.
The [scale control](../../fixtures/native-aot-indexed-closure/cold_owner_ab.py) uses the frozen
closure drivers and 62/64-entry filler digests from the
[construction comparison](selective-arrays.md).
The filler puts each unrelated object in a Map entry and in a temporary eight-reference Array
(six references in the tail Array of the first batch).
The two-entry case uses only the paired-Array Map seed.
Each size commits frontier zero in a setup process, then opens that database in a fresh
process to deliver the single point.
The measurements below use that second process.

| Map entries | Array owners at wake | Unrelated filler objects | Framed small-state bytes at wake | Canonical `ARRY` bytes at attach | Canonical `ARRY` bytes at publish | Exact slot records at attach | Attach logical bytes |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 3 | 0 | 20,907 | 184 | 184 | 3,390 | 278,703 |
| 1,024 | 131 | 1,022 | 47,026 | 26,248 | 26,248 | 3,518 | 307,382 |
| 40,256 | 5,035 | 40,254 | 1,047,442 | 1,026,664 | 1,026,664 | 8,422 | 1,405,878 |

Each transfer column counts the bytes in one actual SQLite-to-Rust canonical section event.
Publication reads the old section to update the derived index when the point adds its output
Array.
The Map phase, validation phases, and release transferred zero canonical Array bytes.
Logical byte counts describe the store reader payload and exclude pager, filesystem and
device traffic.

The point performed one Map header read, one keyed read and one returned row at each size,
transferring 107 logical bytes in the Map phase.
The single output was `[2, 2, 0, 7, 1]` with 8,114,305 raw fuel, 123 whole fuel,
999,877 remaining fuel and 112 dispatches.
The fixture checked Map keys 1 and 2 and their referents in the committed database,
including the cold object's `unrelated` value of 99.
The measured process fetched one selected closure record and zero cold owner, cold
property, filler owner or filler property records.
A slot page containing the cold object transferred during publication.
The number of filler objects whose owner or property overlapped a transferred page was
0, 59 and 138, respectively.
The fixture reads the canonical inventory before delivery and checks the committed cold
property afterward using its own read-only SQLite connections.

The 40,256-entry case committed and woke within the 1,048,576-byte framed small-state limit.
The next 64-entry batch reached 40,320 entries, then bootstrap returned
`Unsupported("mutable publication control or geometry limit")` before attachment or
committing any small sections.
This boundary applies to the frozen setup and batch schedule.

Run from the repository root.

```sh
python3 rust/engine/targets/native/fixtures/native-aot-indexed-closure/cold_owner_ab.py --projected-scale
```
