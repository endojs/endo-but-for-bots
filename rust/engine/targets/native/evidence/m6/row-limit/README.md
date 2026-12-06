# Collecting one row beyond the M6G1 trial ceiling

At `ab4f208f3`, a reopened SQLite machine refused collection of a 4,097-row Map
before reading any Map rows. The guest could still look up its selected object and
publish its output. A disposable build increased only the indexed-row ceiling from
4,096 to 4,097. With the same default consumer limits, the existing collector traced
the Map and the store published the result.

| Build and population | Outcome | Whole guest fuel | Logical heap bytes submitted for publication |
| --- | --- | ---: | ---: |
| Stock, 4,096 rows | Published | 23,732 | 78,460 |
| Stock, 4,097 rows | Geometry refusal | — | — |
| Disposable build, 4,096 rows | Published | 23,732 | 78,460 |
| Disposable build, 4,097 rows | Published | 23,737 | 78,460 |

The larger predecessor had 19,670 allocated slots and 92,466 chunk bytes after the
initial point delivery. Both fit under the stock slot and chunk limits.
Through the 4,097-row collection and publication, SQLite reported 4,097 Map body reads,
19,650 individual slot reads and one slot-page read. The write set included one changed
slot record, one slot page and two chunk extents. Collection emitted no guest output.
After closing and reopening, a separate notification produced the expected callback
and Promise reaction. A later lookup still returned the selected object.

Adding one row to the limit increased the collection component of the host's modeled
replay reserve from 1,116,708,536,320 to 1,116,876,311,040 work units. Both fit within
the default allowance of 2,251,799,813,685,248. These are admission bounds. The write-set
bytes are logical inputs to the publication gate. Neither measures device I/O.

The comparison isolates the indexed-row gate in this heap. Increasing it can also
change recovery admission, while heaps with many dead objects can hit the publication
write limits. The million-entry seed exceeds both the row and slot ceilings.
The [collection requirements](../../../../../spec/registries/native-collection-publication.md#qualifying-the-next-collection-geometry)
keep these cases separate. The production profile retains the 4,096-row ceiling.

## Reproduction

Use a checkout with the initialized Moddable submodule, generated XSnap bundles,
cached Cargo dependencies and Rust 1.91.1. Copy the [runner](run.sh),
[fixture extension](trial.rs), [observer](observe.py) and [checker](check.py) into a
temporary directory and run `bash run.sh /path/to/endo` there.
Both arms use the pinned combined-history fixture, a fresh SQLite database per history
and the same write-set observer. The [recorded runs](observations.tar.xz) preserve both
logs and the checksummed executable identities.
