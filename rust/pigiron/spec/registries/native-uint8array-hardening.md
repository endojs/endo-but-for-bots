---
id: native-uint8array-hardening
kind: registry
target: rust
depends: [workload-measurement, realm, meter, script-binary-views]
affects: [PERF-INPUT-1, METER-HARDEN-1, REALM-HARDEN-1]
---

# Hardening an existing Uint8Array

The [native SQLite workload](../../tests/workload_uint8_harden.rs) measures a delivery
running `harden(view);` after allocating the views, populating the selected 4 KiB pages,
admitting the scripts and committing the initial state.
The warm case reuses the store. The cold case reopens the database in a fresh process.
The measurement starts at delivery entry and ends before delivery finalization and commit.
Object identity, ordinary child descriptors and alias writes are checked separately.

```sh
cargo test --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden -- --nocapture
cargo test --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden 100_mib_dense -- --ignored --nocapture --test-threads=1
```

These observations use the native debug build on Darwin arm64 and Rust 1.91.1,
with Script profile 50 and schedule `pigiron-script-work-50`.
Each elapsed time is a single observation in milliseconds.

| View | Backing | Populated pages | Extra descriptors | Fuel | Warm ms | Cold ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 B | 64 KiB | 16 | 0 | 22 | 1.26 | 5.89 |
| 64 KiB | 64 KiB | 16 | 0 | 22 | 1.19 | 5.96 |
| 1 MiB | 1 MiB | 256 | 0 | 22 | 1.29 | 5.98 |
| 8 B | 100 MiB | 3 | 0 | 22 | 1.42 | 5.53 |
| 100 MiB | 100 MiB | 3 | 0 | 22 | 1.25 | 5.45 |
| 8 B | 100 MiB | 25,600 | 0 | 22 | 1.58 | 6.18 |
| 100 MiB | 100 MiB | 25,600 | 0 | 22 | 1.42 | 5.89 |
| 8 B | 64 KiB | 16 | 3 | 25 | 1.48 | 5.77 |
| 0 B | 64 KiB | 16 | 0 | 22 | 1.30 | 5.72 |

Every measured delivery performed zero backing-page point reads and writes.
The baseline read 59 records (1,332 bytes) and staged nine (180 bytes).
The three-descriptor control read 83 records (1,884 bytes) and staged 15 (282 bytes).
A separate verification delivery wrote a byte through the hardened view and read it
through an overlapping alias, recording four backing-page reads and one backing-page write.
The fixed guest allocation ceiling for this run was 104,857,600 bytes.
The test compares work across sizes and cache states. Elapsed time has no pass threshold.

Guest setup of the dense 100 MiB fixture wrote one nonzero byte per backing page,
using 2,560,158 fuel and staging 104,857,600 payload bytes. Setup took 5.69 s, and
publication took 0.12 s. The SQLite database, WAL and shared-memory file lengths
after setup were 4,096, 121,919,072 and 262,144 bytes respectively. Both dense view
lengths were measured against the same committed initial state.

The ordinary descriptor graph is held fixed for the size comparisons.
Legacy persisted property lists can also contain numeric shadow records.
Filtering those records takes work proportional to stored keys and is outside this fixture.

The same workload on Script profile 6 at revision `1f8335a84` consumed 22 and 25
fuel for the baseline and extra descriptors, with zero backing-page I/O in both.

## Native profile 51

The shared workload also exercises Script profile 51 with its own authenticated Code
and `pigiron-script-work-51` schedule.
Both full-length views used 22 fuel, read 59 logical records (1,332 bytes) and
staged nine (180 bytes), with zero backing-page reads or writes.
Under both profiles the view became nonextensible, its ordinary child and grandchild
were frozen, and a write to an indexed byte remained visible through the overlapping alias.

| View | Populated 4 KiB pages | Warm ms | Fresh-process reopen ms |
| ---: | ---: | ---: | ---: |
| 100 MiB | 3 | 1.17 | 5.59 |
| 100 MiB | 25,600 | 1.39 | 5.84 |

These are single native debug observations on Darwin arm64 with Rust 1.91.1.
The fully populated fixture staged 104,857,600 payload bytes during setup.

## Native profile 52

The shared fixture provisions Script profile 52 and checks the
`pigiron-script-work-52` schedule in both the warm store and the fresh-process reopen.
These are single optimized observations on Darwin arm64 with Rust 1.91.1 and SQLite.

| View | Populated 4 KiB pages | Warm ms | Fresh-process reopen ms |
| ---: | ---: | ---: | ---: |
| 100 MiB | 3 | 0.40 | 1.61 |
| 100 MiB | 25,600 | 0.57 | 1.94 |

Both full-length views used 22 fuel, read 59 records (1,332 bytes), and staged nine
records (180 bytes) with zero backing-page reads or writes during hardening.
The separate verification delivery checked the frozen ordinary descendants and view
identity, then read an indexed write from the hardened view through an overlapping alias.
Dense setup populated all 25,600 backing pages, staged 104,857,600 payload bytes,
and took 2.16 s before the 77 ms publication.

A fresh process opens a committed sparse 100 MiB fixture and runs harden with 21 fuel,
one less than the measured successful delivery.
The delivery must exhaust fuel with zero backing-page reads or writes.
Separate deliveries before group discard and after reopen check the original view's
identity, extensibility, and writable, configurable child descriptors without reading
backing pages.
Replay from the same committed seed with exactly 22 credits must reach quiescence
with zero fuel remaining and zero backing-page I/O.
A separate verification delivery checks the successful harden and alias write using four
backing-page reads and one write.

## Native release build

At revision `98d717562`, the optimized Rust binary hardened an existing 100 MiB view
with the same 22 fuel and zero backing-page reads or writes in every run.
The table gives the median delivery time from three runs per cell on Darwin arm64
with Rust 1.91.1 and SQLite.
The fresh-process measurement starts after SQLite opens and ends before commit.

| Script profile | Populated 4 KiB pages | Warm ms | Fresh-process ms |
| ---: | ---: | ---: | ---: |
| 50 | 3 | 0.41 | 1.61 |
| 50 | 25,600 | 0.61 | 1.95 |
| 51 | 3 | 0.42 | 1.68 |
| 51 | 25,600 | 0.60 | 2.04 |

The native release profile 54 regression repeats this comparison with the same 1 MiB control.
Across three runs, a full 100 MiB view used 22 credits and zero backing-page reads or
writes, both warm and after reopening SQLite in a fresh process.
The dense seed contained all 25,600 pages, totaling 104,857,600 bytes.
Median hardening times in this run were 0.41 ms warm and 1.78 ms after reopen for a
three-page sparse seed, and 0.66 ms warm and 2.15 ms after reopen for the dense seed.
The subsequent alias check read four backing pages and wrote one in each case.

Run the following three times to collect the same cases.
Each parent workload launches the child fixture with its own database path and schedule.

```sh
cargo test --release --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden -- --include-ignored --skip reopen_uint8_harden_child \
  --test-threads=1 --nocapture
```

## Native release profile 55

The profile 55 workload admits the Code under `pigiron-script-work-55`.
These are median hardening delivery times from three optimized runs on Darwin arm64
with Rust 1.91.1 and SQLite.
The fresh-process measurements start after the database opens and end before commit.

| View | Backing | Populated 4 KiB pages | Warm ms | Fresh-process ms |
| ---: | ---: | ---: | ---: | ---: |
| 8 B | 1 MiB | 256 | 0.491 | 2.000 |
| 1 MiB | 1 MiB | 256 | 0.509 | 2.034 |
| 8 B | 100 MiB | 3 | 0.424 | 1.866 |
| 100 MiB | 100 MiB | 3 | 0.424 | 1.851 |
| 8 B | 100 MiB | 25,600 | 0.695 | 2.268 |
| 100 MiB | 100 MiB | 25,600 | 0.596 | 2.200 |

Every row used 22 credits, read 59 logical records (1,332 bytes), and staged
nine records (180 bytes), with zero backing-page reads or writes.
The follow-up checked identity and frozen ordinary descendants, then wrote through the
hardened view and read the byte through the overlapping alias.
It read four backing pages and wrote one.
Dense setup used 2,560,158 credits and staged 104,857,600 payload bytes across all
25,600 backing pages.
The median setup time was 2.325 s and the median publication time was 84.304 ms.

In each run the sparse 100 MiB rollback control exhausted all 21 credits with zero
backing-page I/O.
Guest checks before group discard and after reopening confirmed the original view
identity, extensibility, and writable and configurable child descriptors.
Replay from the same committed seed completed with exactly 22 credits and zero
backing-page I/O.
The alias verification after replay read four backing pages and wrote one.

The standard native profile 55 workload tests the entire 100 MiB view on both sparse
and fully populated backing stores.
The dense case uses a single initial checkpoint for the warm and fresh-process reads.

Run the profile 55 cases three times to reproduce the measurements.

```sh
cargo test --release --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden native_uint8_harden_profile_55 \
  -- --include-ignored --test-threads=1 --nocapture
```

## Native release profile 56

Three optimized runs on Darwin arm64 with Rust 1.91.1 exercised the same guest
under `pigiron-script-work-56`.
The table reports median elapsed time inside the hardening delivery.

| View and backing | Populated 4 KiB pages | Warm (ms) | Fresh process (ms) |
| --- | ---: | ---: | ---: |
| 1 MiB | 256 | 0.54 | 2.24 |
| 100 MiB | 3 | 0.44 | 2.08 |
| 100 MiB | 25,600 | 0.60 | 2.43 |

Each case consumed 22 credits and read or wrote zero backing pages.
The full 100 MiB view and an 8-byte view over the same dense backing incurred the
same 59 metadata reads and nine writes.
The cold sparse control exhausted 21 credits, retained the original guest descriptors
and completed on replay with 22.
The follow-up guest verification changed a byte through the hardened view and read it
through the overlapping alias.
Reproduce with the profile 55 command above using `native_uint8_harden_profile_56`.
Both the dense and sparse profile 56 cases run in the standard native test suite.

## Native release profile 57

Three optimized runs on Darwin arm64 with Rust 1.91.1 used the normal SQLite adapter
and authenticated Code under `pigiron-script-work-57`.
The table reports median elapsed time inside the hardening delivery.

| View | Backing | Populated 4 KiB pages | Warm (ms) | Fresh process (ms) |
| ---: | ---: | ---: | ---: | ---: |
| 1 MiB | 1 MiB | 256 | 0.486 | 2.179 |
| 8 B | 100 MiB | 3 | 0.399 | 2.033 |
| 100 MiB | 100 MiB | 3 | 0.404 | 2.054 |
| 8 B | 100 MiB | 25,600 | 0.682 | 2.496 |
| 100 MiB | 100 MiB | 25,600 | 0.580 | 2.431 |

Each row consumed 22 credits with 59 metadata reads (1,332 bytes), nine writes (180
bytes), and zero backing-page reads or writes during hardening.
The dense seed staged 104,857,600 payload bytes using 2,560,158 credits.
In each run, the cold sparse rollback control exhausted its 21 credits without touching
backing pages, preserved the original descriptors after reopen, and replayed with 22
credits.
Follow-up guest verification checked the hardened descriptors, wrote through the hardened
view, and read the byte through an overlapping alias.
It read four backing pages and wrote one.

```sh
cargo test --release --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden native_uint8_harden_profile_57 \
  -- --nocapture --test-threads=1
```

## Native release profile 58

Three optimized runs on Darwin arm64 with Rust 1.91.1 used the normal SQLite adapter
and authenticated Code under `pigiron-script-work-58`.
The table reports median elapsed time inside each successful hardening delivery.

| View | Backing | Populated 4 KiB pages | Warm (ms) | Fresh-process delivery (ms) |
| ---: | ---: | ---: | ---: | ---: |
| 1 MiB | 1 MiB | 256 | 0.474 | 2.202 |
| 8 B | 100 MiB | 3 | 0.402 | 2.052 |
| 100 MiB | 100 MiB | 3 | 0.398 | 2.031 |
| 8 B | 100 MiB | 25,600 | 0.620 | 2.349 |
| 100 MiB | 100 MiB | 25,600 | 0.542 | 2.176 |

Each delivery used 22 credits, 59 metadata reads (1,332 bytes), nine writes (180 bytes),
and zero backing-page reads or writes.
The dense seed staged 104,857,600 payload bytes using 2,560,158 credits.
The sparse and dense 100 MiB one-short controls exhausted 21 credits without touching
backing pages and preserved the original descriptors before discard and after reopen.
Each replay succeeded with 22 credits from the same seed head.
The dense delivery in the table runs first in its own fresh process.
A separate fresh process performed rollback and reopen, then replayed with a median
hardening time of 0.726 ms.
Follow-up guest verification checked the hardened descriptors, wrote through the hardened
view, and read the byte through an overlapping alias.
It read four backing pages and wrote one.
Wall times are observations only.

```sh
cargo test --release --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden native_uint8_harden_profile_58 \
  -- --nocapture --test-threads=1
```

## Cold browser fixture

The profile 50 fixture seeds IndexedDB from guest Code, delivers `harden(view);` in
a fresh Chrome process, and checks the committed result in a third process.
It writes 1,024 backing pages per publication across 25 publications, using the
existing WASI transport limit. The same IndexedDB database, browser profile and
origin serve every phase.

In Chrome 158.0.8127.37 on Darwin arm64 with optimized WASI Code from Rust 1.91.1,
setup took 92.63 s and 2,202,202 credits.
It published 25,600 distinct 4 KiB backing pages, totaling 104,857,600 payload bytes.
The largest WASI message was 8,435,789 bytes.
Cold hardening took 119 ms and 22 credits with zero backing-page reads and writes.
The follow-up guest check observed the same view, frozen child and grandchild,
unchanged boundary bytes, and the updated byte through the overlapping alias.
Its five backing-page reads and one write confirmed that the trace detects payload I/O.
Elapsed times include Wasm instantiation, IndexedDB requests and publication.
The timer starts after Chrome startup, Wasm compilation and opening the IndexedDB connection.

```sh
cargo build --release --locked -p pigiron --features browser-cli \
  --bin pigiron-browser --target wasm32-wasip1
PIGIRON_WASM=target/wasm32-wasip1/release/pigiron-browser.wasm \
  PIGIRON_VM_PROFILE=dense-large-byte-views node rust/pigiron/browser/test-vm.mjs
```

## Native release profile 59

The strengthened native fixture ran three times under `pigiron-script-work-59` on
Darwin arm64.
Each case used 22 credits, 59 metadata reads (1,332 bytes) and nine metadata writes
(180 bytes), with zero backing-page reads or writes during hardening.
The timed region covers the guest hardening delivery on an existing backing store.
The table reports median elapsed delivery time.

| View | Backing | Populated 4 KiB pages | Warm (ms) | Fresh process (ms) |
| ---: | ---: | ---: | ---: | ---: |
| 8 B | 100 MiB | 3 | 0.402 | 2.073 |
| 100 MiB | 100 MiB | 3 | 0.403 | 2.083 |
| 8 B | 100 MiB | 25,600 | 0.681 | 2.486 |
| 100 MiB | 100 MiB | 25,600 | 0.583 | 2.443 |

A separate fresh process exhausted 21 credits, checked the original descriptors across
discard and reopen, and replayed successfully with 22 credits.
Median replay time was 0.740 ms on the dense backing and 0.420 ms on the sparse backing.

After successful hardening, the first verification wrote through the hardened view and
read the byte through an overlapping alias, with four backing-page reads and one write.
A second verification checked that the own `child` descriptor remained enumerable.
It then wrote through the alias and read the new byte through the hardened view, with
two backing-page reads (8,192 bytes) and one backing-page write (4,096 bytes).
Both directions were exercised on the full and 8-byte views with dense and sparse
backing, warm and in a fresh process.
Reproduce with the profile 58 command above using `native_uint8_harden_profile_59`.

## Native release profile 60

Three optimized native runs exercised the descriptor APIs and hardened byte views backed
by the same 100 MiB SQLite fixtures.
Hardening consumed 22 credits, read 59 metadata records (1,332 bytes) and wrote nine
metadata records (180 bytes), with zero backing-page reads or writes in every case.
Elapsed delivery times below are medians and exclude creating and populating the buffer.

| View | Populated 4 KiB pages | Warm (ms) | Fresh process (ms) |
| ---: | ---: | ---: | ---: |
| 8 B | 3 | 0.450 | 2.650 |
| 100 MiB | 3 | 0.454 | 2.609 |
| 8 B | 25,600 | 0.694 | 3.024 |
| 100 MiB | 25,600 | 0.648 | 3.063 |

Separate deliveries exhausted 21 credits, reopened the unchanged checkpoint and
replayed successfully with 22 credits.
Both aliases remained writable and reflected each other's byte updates.
On both sparse and fully populated backings, requesting every descriptor of the
100 MiB view hit the own-key count limit before any backing-page I/O.
Requesting the descriptors of an eight-byte view of the same buffer performed eight
backing-page reads.
Reproduce with the profile 58 command above using `native_uint8_harden_profile_60`.

## Native release profile 61

The JSON successor ran the same SQLite hardening and descriptor probes three times.
The full 100 MiB view used 22 credits and zero payload reads or writes for both
three populated pages and all 25,600 populated pages.
Each hardening delivery read 59 metadata records (1,332 bytes) and wrote nine (180 bytes).
The 21-credit rollback and the mutations through overlapping views also passed.

| View | Populated 4 KiB pages | Median warm (ms) | Median fresh process (ms) |
| ---: | ---: | ---: | ---: |
| 8 B | 3 | 0.445 | 2.625 |
| 100 MiB | 3 | 0.464 | 2.721 |
| 8 B | 25,600 | 0.683 | 3.022 |
| 100 MiB | 25,600 | 0.619 | 3.052 |

Timings exclude filling the buffers. Reproduce with the profile 58 command above
using `native_uint8_harden_profile_61`.

## Native development profile 62

In the Proxy integration build, an eight-byte view and a 100 MiB view with the
same ordinary descriptor graph each consumed 22 credits, independent of whether three
or all 25,600 backing pages were present.
In both cases hardening read 67 metadata records (1,402 bytes) and wrote nine (180 bytes).
It read and wrote zero backing pages.
Three optimized native runs at revision `ad2920ce9` produced the following medians.
Each run populated all 25,600 pages in a new SQLite store.
Elapsed delivery times exclude seed creation and process startup.

| View of the dense buffer | Median warm (ms) | Median fresh process (ms) |
| --- | ---: | ---: |
| 8 B | 0.619 | 3.004 |
| 100 MiB | 0.580 | 2.939 |

The regression assertions compare fuel and I/O.
At 21 credits the VM rolled back, and replay at 22 credits preserved alias behavior.
Run the profile 58 command above with `native_uint8_harden_profile_62`.

A separate native test reopens a sparse 100 MiB view and attaches a callable Proxy through
an ordinary data property, an accessor getter, an accessor setter and the view's prototype.
Hardening rejects each case without invoking a trap or reading or writing a payload page.
The view and previously visited child objects retain their original extensibility and descriptors.
The test also hardens the revoker, invokes it, and repeats the rejection with the revoked Proxy.

## Native development profile 63

With normal ObjectEnumeration63 provisioning, hardening views with the same ordinary
descriptor graph used 22 credits, 67 SQLite metadata reads (1,402 bytes) and nine
writes (180 bytes).
The delivery performed zero backing-page reads or writes for eight-byte and 100 MiB views
over backings with either three or 25,600 populated 4 KiB pages.
At 21 credits the full views rolled back without payload I/O.
Fresh SQLite processes reopened the unchanged checkpoints and replayed at exactly 22 credits.
Checks after committing and reopening the hardened state verified object identity and
writes through both overlapping views.

| Full 100 MiB view | Populated 4 KiB pages | Warm delivery (ms) | Fresh-process delivery (ms) |
| --- | ---: | ---: | ---: |
| Sparse | 3 | 1.095 | 10.317 |
| Dense | 25,600 | 1.459 | 10.994 |

Timing samples are from one unoptimized Darwin arm64 run with Rust 1.91.1.
They cover the delivery after artifact admission and exclude seed creation, process startup,
and finalization.

Three optimized native runs at `ae9c89713` measured the following median delivery times
on Darwin arm64 with Rust 1.91.1. Each run created new SQLite stores.
Each cell had the same 22-credit cost and zero backing-page accesses.
Fresh-process runs reopened the store with the OS filesystem cache available.

| Populated pages in 100 MiB backing | View length | Warm (ms) | Fresh process (ms) |
| ---: | ---: | ---: | ---: |
| 3 | 8 B | 0.461 | 2.883 |
| 3 | 100 MiB | 0.433 | 2.892 |
| 25,600 | 8 B | 0.664 | 3.333 |
| 25,600 | 100 MiB | 0.635 | 3.315 |

To reproduce the timing sample, run the first command below three times with `--release`.
The test asserts the deterministic work and store operations. Elapsed time is observational.

Direct `ArrayBuffer` and `Uint8Array` allocations at 104,857,600 bytes each completed
in 1,638,412 credits under `pigiron-script-work-63`.
Both constructors rejected 104,857,601 bytes with the `view-bytes` resource limit.

```sh
cargo test --locked -p pigiron --features native-sqlite,conformance-cli \
  --test workload_uint8_harden native_uint8_harden_profile_63_workload -- --exact --nocapture
cargo test --locked -p pigiron --features native-sqlite,conformance-cli,checkpoint-transfer \
  --test large_byte_views direct_allocations_use_the_installed_profiles_limit_and_byte_tariff \
  -- --exact --nocapture
```

### Scoped RegExp native profile 64

The same workload passed on `pigiron-script-work-64` with sparse and fully populated
100 MiB backings. The full view and eight-byte control each used 22 credits,
67 metadata reads (1,402 bytes), nine metadata writes (180 bytes), and zero backing-page
reads or writes. Fresh-process checks covered rollback at 21 credits, replay at 22,
and writes through overlapping views after reopening the committed checkpoint.
Direct `Uint8Array` and `ArrayBuffer` construction accepted 104,857,600 bytes and
rejected 104,857,601 bytes under the installed profile.
Run the native commands above with `native_uint8_harden_profile_64_workload` for the
hardening case and the same direct-allocation test for the constructor boundary.

One optimized Darwin arm64 run with Rust 1.91.1 measured 0.662 ms warm and
3.218 ms after reopening a fully populated 100 MiB backing in a fresh process.
The sparse backing measured 0.455 ms warm and 2.801 ms after reopening.
The sample covers the hardening delivery and excludes process startup, artifact
admission and commit. The OS file cache was available.

### Array search native profile 65

Both native constructors accepted 100 MiB and rejected one byte more.
The sparse and fully populated 100 MiB SQLite views and their eight-byte controls
each hardened in 22 credits with 67 metadata reads, nine metadata writes, and
zero backing-page reads or writes. Fresh processes verified rollback at 21 credits,
replay at 22, and bidirectional indexed aliasing after publication.
Run `native_uint8_harden_profile_65_workload` and the direct-allocation test above.

On an optimized Darwin arm64 build of the final native store at `e92961a90`,
hardening a fully populated 100 MiB view took 0.597 ms warm and 3.505 ms after reopen.
The sparse 100 MiB view took 0.561 ms warm and 3.110 ms after reopen.
Each time is one observation of the delivery with the OS file cache available.
Populating all 25,600 pages in the dense fixture took 4.716 s before its 96 ms commit.

### Numeric globals native profile 66

On `pigiron-script-work-66`, the sparse and dense 100 MiB SQLite views and their
eight-byte controls each used 22 credits, 67 metadata reads (1,402 bytes), nine
metadata writes (180 bytes), and zero backing-page reads or writes.
Fresh processes verified rollback at 21 credits, replay at 22, and bidirectional
indexed aliasing after reopening the committed checkpoint.

One optimized Darwin arm64 run with Rust 1.91.1 measured the delivery times below.
The OS file cache was available.

| View length | Populated pages in 100 MiB backing | Warm (ms) | Fresh process (ms) |
| ---: | ---: | ---: | ---: |
| 8 B | 3 | 0.448 | 3.421 |
| 100 MiB | 3 | 0.448 | 3.339 |
| 8 B | 25,600 | 0.665 | 3.732 |
| 100 MiB | 25,600 | 0.591 | 3.619 |

Populating the 25,600 backing pages took 2.896 s before a 113 ms commit.
Run the native commands above with `--release` and
`native_uint8_harden_profile_66_workload`.

Direct `ArrayBuffer` and `Uint8Array` construction each accepted 104,857,600 bytes
at 1,638,412 credits, including a 12-credit zero-length baseline, and rejected
104,857,601 bytes with the `view-bytes` limit.
Run `direct_allocations_use_the_installed_profiles_limit_and_byte_tariff` as above
with `--release`.

### Weak collections native profile 67

The native Rust workload used layout-4 SQLite and `pigiron-script-work-67`.
Hardening an eight-byte control, a 100 MiB view with three populated backing pages,
and a 100 MiB view with all 25,600 backing pages populated each used 22 credits,
67 metadata reads (1,402 bytes), nine metadata writes (180 bytes), and zero
backing-page reads or writes.
Separate verification deliveries check exact post-harden lengths and bidirectional
indexed writes through overlapping views at the first and last byte of the eight-byte
and 100 MiB views, both warm and after a fresh-process reopen.
At 21 credits the delivery rolled back, and replay at 22 credits succeeded.

In one optimized Rust 1.91.1 run on Darwin arm64, the fully populated view took
0.605 ms warm and 3.817 ms after reopening in a fresh process.
These timings cover the hardening delivery with the OS file cache available.
The direct-allocation test also checked `Uint8Array` and `ArrayBuffer` at both
sides of the limit.
Each accepted 104,857,600 bytes at 1,638,412 credits and rejected 104,857,601 bytes.

Run the commands above with `--release` and `native_uint8_harden_profile_67_workload`
for the hardening case.

### Native finalization-cell profile 68

The native Rust 1.91.1 development build repeated the workload on the explicit
finalization-cell SQLite layout with `pigiron-script-work-68`.
The eight-byte control and both 100 MiB views (three and 25,600 populated pages)
used 22 credits, 67 metadata reads totalling 1,402 bytes, nine metadata writes
totalling 180 bytes, and zero backing-page reads or writes during hardening.
Those counts held in the original process and in a fresh process.
At 21 credits the hardening attempt rolled back with zero backing-page operations.
A separate verification saw the original descriptors, and replay at 22 succeeded.
Post-harden alias writes in each direction exercised the page counters independently.

The direct length constructors for both Uint8Array and ArrayBuffer used 1,638,412
credits at 104,857,600 bytes, including the 12-credit zero-length baseline.
Both reported the `view-bytes` quota at 104,857,601 bytes.
The dense fixture setup additionally populated every page and used 2,560,158 credits.
These setup costs are separate from hardening.

Run the following from the PigIron crate.

```sh
cargo test -p pigiron --all-features --test workload_uint8_harden \
  native_uint8_harden_profile_68_workload -- --nocapture
cargo test -p pigiron --all-features --test large_byte_views \
  direct_allocations_use_the_installed_profiles_limit_and_byte_tariff -- --nocapture
```
