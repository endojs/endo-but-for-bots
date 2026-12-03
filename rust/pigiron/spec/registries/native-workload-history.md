---
id: native-workload-history
kind: registry
target: rust
depends: [workload-measurement, heap, turn, sqlite, script-object-methods]
affects: [PERF-HISTORY-1, PERF-PUBLICATION-1, HEAP-LAZY-1, HEAP-EXECUTION-1, TURN-PUBLISH-1]
---

# Native SQLite workload history baseline

Run from the repository root:

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 \
  cargo test --locked -p pigiron --features native-sqlite --test workload_history -- --nocapture
```

The [fixture](../../tests/workload_history.rs) uses Script checkpoint format 16,
fuel schedule `pigiron-script-work-16`, and native SQLite with WAL and synchronous FULL.
The numbers below were collected on macOS 26.6.2 arm64 with Rust 1.91.1 and bundled SQLite 3.45.0.
Each vat starts from an empty database and admits the same seven scripts before measurement.
The fixture runs 8 or 16 history deliveries with a 100,000-credit allowance and either
one publication per input or one publication for the whole sequence.
Once per history, an extra 300-credit delivery mutates the retained marker and stages a
syscall before exhausting fuel.
The next successful publication preserves the earlier quiescent input without the failed
mutation or output.
Every other successful history delivery emits one byte, and each publication retires
the previous batch after its output has been observed.

Each history input creates a self-cycle with no retained guest reference, and starts an
ordinary async function whose frame retains a small object while awaiting one shared Promise.
The computed property name on each retained object is either reused or drawn from a
distinct equal-width sequence.
The Promise settlement drains those handlers in one input, and a second input reads
the still-rooted marker and completion count.
The warm comparison reuses its SQLite store.
The cold comparison closes that store and settles from a fresh process with only the
database path, using committed source grants.
The process shares the host's filesystem cache.

The [native reclamation qualification](native-reclamation-checks.md) uses this history to
check live pending captures and dead settled state independently.

## Observations

Logical retained bytes are the sum of key and value lengths in the stated SQLite namespace.
Outbox bytes count payloads separately.
The read-only inventory runs outside the timed window.
Both naming policies and both publication policies yielded the same heap and execution
inventory at the same history length.

| Checkpoint | Heap rows / bytes | Execution rows / bytes | Unreferenced cycle properties | Captured properties | Active async roots |
| --- | ---: | ---: | ---: | ---: | ---: |
| Setup | 233 / 7,054 | 26 / 1,356 | 0 | 0 | 0 |
| 8 pending | 777 / 36,634 | 202 / 9,412 | 8 | 8 | 8 |
| 8 settled | 856 / 50,577 | 148 / 6,308 | 8 | 8 | 0 |
| 16 pending | 1,321 / 66,214 | 378 / 17,468 | 16 | 16 | 16 |
| 16 settled | 1,400 / 80,157 | 260 / 10,884 | 16 | 16 | 0 |

The settled frames have been consumed.
Each captured object was held exclusively through its handler and is now unreachable.
Its property and the independently unreachable cycle both remain durable.
The baseline shows partial execution-state cleanup alongside incomplete general heap
reclamation, including retention of allocations that never reached a durable guest root.

The next table covers only the history window, excluding setup and the later two-input
settlement checkpoint.
Staging and publication counts are SQLite adapter record-boundary counters.
Staging includes writes attempted by the rolled-back delivery and repeated writes.
The two columns therefore describe work, while the first table describes retained state.

| Inputs / checkpoint group | Attempts | Quiescent and durable | Rollbacks | Publications | Released syscalls | Staged records / bytes | Publication records / bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 / 8 | 9 | 8 | 1 | 1 | 4 | 979 / 46,981 | 5 / 106 |
| 16 / 16 | 17 | 16 | 1 | 1 | 8 | 1,927 / 89,225 | 9 / 203 |
| 16 / 1 | 17 | 16 | 1 | 16 | 8 | 1,927 / 89,225 | 31 / 534 |

The first two history deliveries cost 119 and 157 credits with reused names, and 124 and 162
with distinct names.
The history emits the even numbers from 2 through the input count, in order, with tag 17.
At the pending checkpoint, the outbox holds the last published batch, which is four
or eight bytes for grouped histories and one byte for the 16-input immediate history.
Settlement publishes four one-byte records in order.
The payloads are `[0, 7, 8, 8]` after eight inputs and `[0, 7, 16, 16]` after sixteen.
The first zero is emitted during the settlement job before queued handlers run.
The probe in the next delivery always uses 108 credits.
Settlement uses 420 or 788 credits respectively.
The 16-input grouped runs agree on all fuel and output observations between warm and
fresh-process settlement.
The immediate-publication runs agree with those observations.

This baseline reports timing through history output retrieval with zero unresolved
publications.
Timing is descriptive and has no acceptance threshold.
Resident memory, VFS bytes and syncs, WAL maintenance attribution, and the independent
untouched-state/dirty-byte sweep remain outside this measurement.
