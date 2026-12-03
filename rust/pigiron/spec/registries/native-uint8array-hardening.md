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
with Script profile 6 and schedule `pigiron-script-work-6`.
Both warm and cold runs returned the same fuel and logical SQLite counters.
Each time is a single observation in milliseconds.

| View bytes | Backing bytes | Extra ordinary descriptors | Fuel | SQLite records read / staged | Warm ms | Cold ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 32,768 | 0 | 22 | 57 / 6 | 0.56 | 0.69 |
| 32,768 | 32,768 | 0 | 22 | 57 / 6 | 0.46 | 0.80 |
| 8 | 65,536 | 0 | 22 | 57 / 6 | 0.50 | 0.68 |
| 65,536 | 65,536 | 0 | 22 | 57 / 6 | 0.51 | 0.69 |
| 8 | 32,768 | 3 | 25 | 81 / 9 | 0.67 | 0.84 |
| 0 | 32,768 | 0 | 22 | 57 / 6 | 0.50 | 0.67 |

Every measured delivery performed zero backing-page point reads and writes.
The baseline read 1,310 record bytes and staged 120 bytes. The three-descriptor
control read 1,862 bytes and staged 186 bytes.
A separate verification delivery on the nonempty views observed the value through
an overlapping alias and recorded four backing-page reads and one backing-page write.
The fixed guest allocation ceiling for this run was 65,536 bytes.
The test compares work across sizes and cache states. Elapsed time has no pass threshold.

The ordinary descriptor graph is held fixed for the size comparisons.
Legacy persisted property lists can also contain numeric shadow records.
Filtering those records takes work proportional to stored keys and is outside this fixture.
