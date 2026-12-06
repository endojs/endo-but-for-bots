# Independent numeric point pilot

This submission was derived from the selective-wake requirements, native Map
vectors and pilot harness interface.
It evaluates scalar Number-key point observations and raw accounting.
It contains no guest or engine implementation.

## Prepare and close the seeds

Use Python 3.8 or later and keep the oracle secret file and seed manifest in a
private harness directory outside the disposable stores and trace directory.

```sh
python3 pilot.py new-secret /private/tmp/pilot-oracle.key
python3 pilot.py seed 1024 /private/tmp/pilot-oracle.key > seed-1024.jsonl
python3 pilot.py seed 1000000 /private/tmp/pilot-oracle.key > seed-1000000.jsonl
```

The first record declares the fixture.
Each subsequent record carries a Number key and a marker assignment in insertion order.
Keys occupy the same exact binary64 magnitude interval, with three missing Numbers
between successive keys.
The keyed marker permutation gives distinct positive uint32 values in each seed,
independent of the Number key representation.
Use the same assignment for equivalent stock and candidate stores.
If multiple adapters need the seed, share only the seed rows with their seeding processes.

For each size, feed the manifest to a separate seeder, create fresh ordinary objects
of identical shape with a single own marker, retain the native Map on the root
compartment global, commit and close.
Keep the marker manifest outside the vat and remove it from the probe's accessible
environment.
Do not store a marker oracle, key-to-marker arithmetic or a copy of the manifest
in guest state or test-only adapter metadata.
Place ordinary payloads with the same shape near selected records if the layout
can control proximity, or record independently which unrelated objects share
the physical neighborhood.
For the co-residency control, observe the deliberate unrelated inspection, acquisition
or decode at the codec/backend that actually touches the payload.
A synthetic event tests checker sensitivity only.

After the seeder has closed, request the probes.

```sh
python3 pilot.py probes 1024 /private/tmp/pilot-oracle.key
python3 pilot.py probes 1000000 /private/tmp/pilot-oracle.key
```

Each row gives the size, case and authorized Number input.
The random case is drawn independently of the markers and excludes the three
fixed hits.
Create a complete closed-seed clone for each arm, preserving required recovery files.
Run the guest once on the clone in a fresh process and supply only the authorized
entry point and Number as guest inputs.
Record exact build and compatibility tuple, meter and collector, store and SQLite
version, counter configuration, seed and clone provenance, and the process
start/open/close boundary in the run dossier.
Keep the filesystem cache arm declared and consistent for paired runs.
The checker receives only raw observation files and the private secret.

## JSONL observation format

Use one file per run with a unique `run` ID.
Start with a `run` record, followed by time-ordered `event` records and one
`result` record, and end with one `summary` record.
Every record carries the same `run` field.
These example records show the schema for an illustrative hit.
A real hit's marker and random key must be generated from the private secret.
The one-line JSON records must remain on separate lines.

```json
{"type":"run","run":"R1","arm":"candidate","size":1024,"case":"first","selectedNumber":1099511627776,"pid":1234,"pageBytes":4096,"tuple":{"artifact":"sha256:…","collector":"…","meter":"…","storage":"…","sqlite":"…"},"counters":{"configuration":"…"}}
{"type":"event","run":"R1","layer":"engine","phase":"delivery","operation":"map-get","purpose":"point","rowClass":"collection","identity":"map-7","logicalSearches":1,"entryRefs":1}
{"type":"event","run":"R1","layer":"pager","phase":"delivery","operation":"acquire","purpose":"opaque-carriage","rowClass":"collection","identity":"db-page-13","acquisitions":1,"transported":4096}
{"type":"event","run":"R1","layer":"codec","phase":"delivery","operation":"decode","purpose":"selected-value","rowClass":"selected","identity":"slot-234","selectedAccesses":1,"bodyAcquisitions":1,"bodyDecodes":1,"examined":40}
{"type":"result","run":"R1","status":"hit","marker":123456789}
{"type":"summary","run":"R1","peakRSS":12000000,"elapsedNs":12000,"phaseNs":{"pre-open":100,"open":3000,"delivery":6000,"publication":0,"deferred":100,"close":2000,"after-close":800}}
```

The exact tuple and counters objects must be nonempty.
Use `status: "miss"` for a successful undefined result, and
`status: "error", "error": "…"` for operational failure.
Only a hit has a marker.
A marker is a positive integer smaller than 2³².
Report peak RSS in bytes and monotonic timing in nanoseconds, measured in or for
the fresh process from just before open until final close and release.
Include every phase in `phaseNs`, using zero only when a phase did no work
or was inapplicable.
Only `open`, `delivery` and `close` require nonzero timing.

Events require a layer, phase, operation, purpose, row or page class and stable
identity within the layer.
Use fixed layer names and document the set and counter mapping before opening seeds.
Use `collection` for all Map-dependent records, including headers, point and
order rows, generations and derived indexes, and for any otherwise unattributed
work that may grow with the collection.
Use `entry`, `root`, `selected`, `output` and `publication` only for the
named fixed classes.
Use `other` for independently bounded ordinary work and `unclassified` for
work whose dependence and role are undetermined.
A selected value's access, acquisition and decode must name the same selected
record within each instrumented layer.
Use a distinct stable identity for each unrelated record that is inspected.
An opaque transfer event can carry pages containing unrelated records without
reporting payload inspection.
Classify physical and logical work at their respective layers, including
retained row reads, WAL/index and recovery activity even without pager traffic.

Every numeric event field is a nonnegative integer, defaulting to zero.
At least one field must be positive.

| Fields | Units and attribution |
| --- | --- |
| `transported`, `examined`, `expanded` | Bytes physically transferred, logically inspected or copied for analysis, and expanded before or during processing |
| `acquisitions`, `cacheRevisits` | Disjoint visit counters for new acquisitions and cached acquisitions |
| `keyInspections`, `entryRefs` | Actual key examinations and logical selected value-reference materializations |
| `selectedAccesses`, `unrelatedAccesses` | Logical visits to selected and unrelated payloads, including inspection or expansion |
| `bodyAcquisitions`, `bodyDecodes` | Selected or unrelated collection-value body fetches and decodes, separately from references |
| `logicalSearches` | Top-level guest operation, emitted once across layers even if no seek follows |
| `scanSteps` | Full-scan work, including scans suppressed before staging or writing |
| `staging`, `writes` | Attempted collection staging and actual persistent writes by row class |
| `directoryBytes`, `scratchBytes`, `metadataRows` | Directory and scratch bytes allocated or processed, and actual metadata records examined |

An event reports one touch or multiple identical touches with proportional
counters and the same identity.
Emit distinct events for independent work, repeated processing of held bytes,
pages with different expansion costs and touched records with different identities.
A row left live in a VDBE cursor is a measured logical read when used again.
Include B-tree comparisons, advances, copied and mapped bytes, WAL and checkpoint
processing, and dirty/free row work using the event operation and purpose fields.
For example, a bounded neighboring index key can count toward key inspections without
an unrelated key-body access.
Opaque physical carriage uses `purpose: "opaque-carriage"` with no logical access
counters.
Capture guest lookup through ordinary dispatch and identify the evidence for zero
dirty attempts even if a digest or dirty gate would skip actual writes.

## Frozen bounds and checks

```sh
python3 pilot.py budgets
python3 pilot.py self-test
python3 pilot.py check /private/tmp/pilot-oracle.key trace-*.jsonl
python3 pilot.py check --matrix /private/tmp/pilot-oracle.key trace-*.jsonl
```

Each layer pays its own aggregate class bound, rather than charging the same
work again across layers.
Events charge the largest of full page carriage for each visit, transported
bytes, examined bytes and expanded bytes.
Retained processing without a page acquisition still pays examined or expanded
bytes and a row event.
The checker applies the registry's 48-visit and 196,608-byte limits at 1,024
entries and 84-visit and 344,064-byte limits at 1,000,000.
Each collection layer has a separate row-event, key and metadata ceiling of
four times its page-visit ceiling.
The fixed classes use 16 visits for entry, 16 for roots, 8 for the selected
body, 4 for output, 16 for publication and 32 for other work.
Their byte ceilings are the full page size times those visits, and their
row-event, key and metadata limits are each twice those visits.
Each class has fixed 64 KiB directory and 64 KiB scratch limits for both scales.
Unclassified work has zero allowance.
These fixed class limits are prospective pilot acceptance limits, not counts
derived from an engine layout.
The reviewer must check class attribution and independence from fixture size
against each adapter's actual trace seams.
Timings and peak RSS are descriptive.

The checker derives hit/miss and expected markers directly from the secret.
It rejects wrong or operational results, repeated logical searches, excess entry
materialization or selected-body activity, unrelated payload access, scans,
collection staging or writes, nonzero unclassified work and exceeded budgets.
A hit must witness one selected access, acquisition and decode within the
per-layer limits.
A miss may not witness any of the three.
No physical page size other than 4 KiB is admitted by this submission.
A new budget needs a separate pre-run freeze and evidence of trace equivalence.

`--matrix` requires all six candidate cases at each size and a first-hit run at
each size for every registered sensitivity arm.
Each sensitivity arm requires the correct scalar result and at least one
specific counter rejection, even if other failures also occur.

| Arm | Intended violation |
| --- | --- |
| `stock`, `compressed-scan` | Full scan or expanded collection budget |
| `preload-open`, `preload-deferred` | Scan or aggregate collection budget |
| `publication-scan` | Scan with writes suppressed |
| `repeated-probes` | Multiple searches or scan |
| `co-resident` | Unrelated body activity |
| `retained-rows` | Excess logical bytes without a new acquisition |
| `idle-directory` | Excess directory work classified as other bounded work |

The retained rows and idle directory arms exercise representative sensitivity
counters only.
The self-test feeds generated observations to the same evaluator.
It also checks that wrong scalar output cannot satisfy a control, cache revisits are
charged, and a suppressed staging attempt fails.
Real controls must operate below or through the adapter, with event evidence that
the implicated phase and layer produced the work.
A checker verdict alone does not prove that counters are complete, processes are fresh,
seed clones are equivalent, events are authentic or a particular SQLite trace
correctly attributes physical and logical activity.
Use external review of the run dossier and an independent adapter observation
for those claims.

The numeric pilot does not cover committed output, the complete successor consumer,
identity-key lookups, pin recovery, idle-heap scale histories or durable mutation.
There is no implemented pin reopen envelope because the pilot has no pin input or
observation interface.
No real engine run or control run was used to choose these bounds.
