# Native sparse arena verification

The [native gate archive](native-gates.tar.xz) records revision
`29a8e179fe199e4cd8a1a6bbb2d5ca54e3350681` on Apple Silicon.
The M3 recipe verified 118 delivery checks, M4 verified 140 Map, heap and collection checks,
and the native hardening pilot verified three verdicts.
The archive includes the recipes' source fingerprints, per-case Cargo artifacts and logs.
An earlier M3 verification detected that a concurrent build had replaced a test executable.
The archived run rebuilt the observations and verified every executable fingerprint.

| Native Rust suite | Passed | Ignored by standard invocation |
| --- | ---: | ---: |
| VM library with consensus and native view hardening | 403 | 1 |
| Snapshot with the consensus VM | 754 | 22 |
| SQLite with the consensus VM | 160 | 7 |

The separately invoked native release fixtures cover the million-entry reference Map
and [publication through aliases of a 100 MiB buffer](publication.md).
The [fresh-process measurement](README.md) compares allocator ownership across three
history sizes.
The VM also compiled for `wasm32-unknown-unknown`.
Browser execution and restart remain M7 work.

## Test262

The native release runner with the XS oracle compared the following complete case
records at Test262 revision `be13516fb6441b950ba8a3df97eb34062c186972`.
SES was disabled for these comparisons.

| Selected files | Files | Covered | Unsupported | Skipped | Changed records |
| --- | ---: | ---: | ---: | ---: | ---: |
| TypedArray constructors | 738 | 710 | 28 | 0 | 0 |
| DataView prototype | 499 | 488 | 11 | 0 | 0 |
| Atomics | 389 | 146 | 13 | 230 | 0 |
| Uint8Array base64 and hex methods | 48 | 46 | 2 | 0 | 0 |
| TypedArray set, copyWithin and slice | 267 | 251 | 16 | 0 | 0 |
| ArrayBuffer prototype | 172 | 145 | 27 | 0 | 0 |

The constructor comparison uses the [previous 738-file report](../../m3/iterator-lookup-language/README.md).
The other 1,375 cases use the corresponding records from the retained whole-tree report.
Across both comparisons, all 2,113 records matched, with zero IronHorse or infrastructure
failures in the selected files.
The archive contains the case reports, provenance and per-scope counts.

The separate locked strict delivery test ran 59 constructor files under both D1 and D2.
Their outcomes and raw receipts matched the retained results case by case.
There were 46 passes and 13 guest throws under each schedule.
The [diagnostics](../../m3/iterator-lookup-language/README.md#why-the-13-subjects-throw)
describe the retained throws.
