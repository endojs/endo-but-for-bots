---
id: native-uint8array-hardening
kind: registry
target: rust
depends: [workload-measurement, realm, meter, script-binary-views]
affects: [PERF-INPUT-1, METER-HARDEN-1, REALM-HARDEN-1]
---

# Hardening an existing Uint8Array

The [native SQLite workload](../../tests/workload_uint8_harden.rs) measures a delivery
running `harden(view);` after creating the views, populating every 4 KiB backing page,
admitting the scripts and committing the initial state.
The warm case reuses the store. The cold case reopens the database in a fresh process.
The measurement starts at delivery entry and ends before delivery finalization and commit.
Object identity, ordinary child descriptors and alias writes are checked separately.

```sh
cargo test --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden -- --nocapture
```

These observations use the native debug build on Darwin arm64 and Rust 1.91.1,
with Script profile 49 and schedule `pigiron-script-work-49`.
Both warm and cold runs returned the same fuel and logical SQLite counters.
Each time is a single observation in milliseconds.

| View bytes | Backing bytes | Extra ordinary descriptors | Fuel | SQLite records read / staged | Warm ms | Cold ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 32,768 | 0 | 22 | 59 / 9 | 1.19 | 4.96 |
| 32,768 | 32,768 | 0 | 22 | 59 / 9 | 1.15 | 5.30 |
| 8 | 65,536 | 0 | 22 | 59 / 9 | 1.33 | 5.03 |
| 65,536 | 65,536 | 0 | 22 | 59 / 9 | 1.14 | 5.03 |
| 8 | 32,768 | 3 | 25 | 83 / 15 | 1.36 | 5.50 |
| 0 | 32,768 | 0 | 22 | 59 / 9 | 1.08 | 5.16 |

Every measured delivery performed zero backing-page point reads and writes.
The baseline read 1,332 record bytes and staged 180 bytes. The three-descriptor
control read 1,884 bytes and staged 282 bytes.
A separate verification delivery on the nonempty views observed the value through
an overlapping alias and recorded four backing-page reads and one backing-page write.
The fixed guest allocation ceiling for this run was 65,536 bytes.
The test compares work across sizes and cache states. Elapsed time has no pass threshold.

The ordinary descriptor graph is held fixed for the size comparisons.
Legacy persisted property lists can also contain numeric shadow records.
Filtering those records takes work proportional to stored keys and is outside this fixture.

The same workload on Script profile 6 at revision `1f8335a84` consumed 22 and 25
fuel for the baseline and extra descriptors, with zero backing-page I/O in both.
