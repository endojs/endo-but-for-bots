# Run the numeric point pilot against native SQLite

Build the fixture driver from the repository root.

```sh
cargo +1.91.1 build --offline --locked --release -p ironhorse-store-sqlite \
  --features ironhorse-vm/consensus --example m4_point
```

From this directory, use Python 3.11 or newer on macOS or Linux and supply a new
output directory outside the seed and oracle locations.
The seed directory must contain `seed-1024.sqlite`, `seed-1024.slots`,
`seed-1000000.sqlite`, and `seed-1000000.slots`.
Supply the converted SQLite files and any recovery files belonging to the closed
seeds.
The executable needs to emit the native trial's JSONL records.

```sh
python3 -B run.py /path/to/m4_point /private/tmp/m4-run \
  --seeds /private/tmp/m4-seeds --secret /private/tmp/m4-oracle.key
python3 pilot.py check --matrix /private/tmp/m4-oracle.key /private/tmp/m4-run/trace-*.jsonl
```

For a scratch run, first create a secret with `pilot.py new-secret` and add
`--create` to the runner command.
The complete checker currently exits 1.
Keep the failed candidate checks and missing sensitivity arms in the evidence.
The runner streams the oracle's seed rows as little-endian `u64` Number keys and
`u32` markers to each legacy seeder using a temporary file.
It waits for the legacy seed to close, clones it, and converts the clone offline.
The slot sidecar consists of one little-endian pair of `u32` coordinates per
insertion ordinal, in instance then property order.
The executable receives the sidecar path during seeding.
The mapping and oracle stay in the runner during probes.

## Process and accounting boundary

The runner records executable, source database, recovery file and sidecar
SHA-256 digests before probing.
Its build tuple defaults to the fixture driver built with the command above.
Supply a JSON object with `--tuple` for differences in the build or provenance.
The runner launches one fresh process for each case using an independent
SQLite clone with any seed WAL, SHM and rollback journal.
It declares a warm filesystem cache arm with no purge.
The probe process receives the cloned database path and authorized Number via
arguments, a fixed locale and empty stdin.
The runner uses `wait4` for that child's peak RSS and a monotonic clock around
spawn through reap.
Each child has a per-process deadline and receives a fresh clone.

Files ending in `.raw.jsonl`, `.stderr` and `.process.json` preserve the child
output, error stream and process status.
`trace-*.jsonl` contains the candidate observations for the unchanged
`pilot.py` checker.
The `plain` observations run arithmetic on a separate clone and are descriptive.
The registered sensitivity arms require separate implementations and runs.
The script reports whether execution produced operational results.
Run the checker separately for budget and scalar verdicts.

| Layer | Trace seam and attribution |
| --- | --- |
| `heap-store` | Each direct slot row fetch pays one acquisition and its serialized bytes. Small sections, slot-length metadata, Map headers and Map rows pay their measured bytes or metadata counters. A returned point row carries one entry reference. Slot pages and chunk extents carry their transferred bytes. These events describe the adapter boundary. |
| `codec` | The instance and marker property coordinates from the sidecar identify one logical selected body. A delivery fetch of the property after the selected instance witnesses the keyed body path and counts one access, acquisition and decode. The direct slot records individually pay their fetch costs in the adapter layer. |
| `engine` | `logicalSearches` counts native dispatch point attempts. The distinct `keyReads` SQL call count remains in the raw outcome. |
| `sqlite-statement` | The outcome's nonzero full-scan step counter is retained as a failure witness aggregated at delivery for this two-phase driver. The raw totals cover the instrumented Map and direct-slot statements. |

The runner uses the sidecar to identify other fixture payloads and the 256-slot
pages that contain them.
A direct read of another payload slot counts as unrelated activity.
A full slot-page read triggers comparison against every unrelated payload
coordinate on that page because the restore path decodes all the page records.
A page length query carries metadata.
The Map wrapper owner recorded in the header, collection section and point
records pay the collection class.
Other slot and section startup records pay the root class provisionally, as do
chunk extents used during fixture restoration.
That attribution needs source review to establish independence from Map size.
Any observed adapter update attempt is charged as collection staging.
The runner leaves oversized root work visible to the original checker.

The raw outcome includes SQL VM steps, direct slot and page counts, aggregate
cached slot reads and slot-directory residency.
Cached slot reads lack identities and phase attribution, while residency captures
an end-state measurement.
The pilot has no SQLite pager acquisition, B-tree comparison, cached SQL row,
WAL recovery, or close-time trace.
Open timing covers SQLite open, with row hooks starting after the connection opens.
Child phase timings cover the reported open, delivery and close intervals.
The summary retains the spawn-to-reap remainder as `unpartitionedNs`, including
pre-open compilation and reporting after close.
The checker requires zero placeholders for unavailable phase splits.
The accounting is partial, and a checker acceptance would require independent
review of counter coverage and class attribution before supporting a bound.
