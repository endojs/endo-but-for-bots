# Populated object-key Maps through the Endo consumer

The [authorized child consumer vector](../../../../spec/registries/native-authorized-child-consumer.md)
now has a fulfillment witness at 1,024 and 1,000,000 live distinct values.
The [Rust test](../../../../../endo/tests/ironhorse_authorized_child_delivery/scale.rs)
uses the public Endo adapter on MemoryStore and M6A1 SQLite for construction, delivery,
replay, publication, reconciliation, logical collection and finalizer notification.
It uses the verified 62- and 64-object fill scripts in groups of at most eight inputs.
The last preparation input registers a separate weak target.
No population step writes store tables directly.

The retained guest object key selects a child closure after reopen.
A fresh object with the same marker misses.
A hardens one view, writes through its overlapping alias, increments the shared cell and
stages three records.
B fulfills the retained await and stages five ordered records.
The funded MemoryStore result and the SQLite replay result agree on those effects and
on the committed logical inventory.
The test audits the full indexed population on both stores before and after the group
and after collection and the final probe.
The audit checks the ordered key/reference pairs and distinct value identities outside
the measured delivery path.

At both sizes A used 13,803,786 raw units and 210 whole units.
B attempted 7,001,301,560 raw units after settling 7,001,138,000 on the one-short arm.
The successful B spent 106,831 whole credits with zero remaining on the exact arm.
The adapter rebuilt one private A and charged 908,423,803,905 recovery units separately
from its guest receipt.
The SQLite hook loses the successful reply and the adapter reconciles that same attempt.
A fresh SQLite attachment then continues from the committed frontier.

| Live values | Preparation inputs / commits | Group frontier | Final frontier | Collection whole fuel |
| ---: | ---: | ---: | ---: | ---: |
| 1,024 | 17 / 3 | 19 | 23 | 6,540 |
| 1,000,000 | 15,626 / 1,955 | 15,628 | 15,632 | 3,003,468 |

At both sizes notification spends 128 whole units and emits the child callback and its
job in order.
Repeating notification spends zero and adds no effects.
The cold probe spends 408 whole units and verifies the selected closure, weak target,
aliased bytes and resumed completion.
After SQLite opens, resumed attachment, guest probing and publication together
transfer one selected Map row, 3,437 slot records, one full slot page and four extents
at both sizes.
The test enforces fixed caps of 4,096 slot records or projections, two full pages and
four extents.
SQLite's raw connection and format validation run before the adapter constructs these
counters, and the figures count logical transfers through detachment.
A [separate connection-cold test](sqlite-cold-open.md) covers both M6A1 open validation
passes on prepared stores of both sizes and measures SQLite statements and progress callbacks.
The [fresh-process pager measurements](public-adapter-pager/README.md) cover SQLite open
through last close for both histories and populations, including WAL requests.
Device reads remain unmeasured.

The single full debug run took 165 seconds, including 42 seconds preparing MemoryStore
and 68 seconds preparing SQLite.
The closed million-entry SQLite seed occupied 212,082,688 bytes.
Peak fill-group recovery reservation was 47,269,491,321,476 units on both stores with
the default 2,251,799,813,685,248-unit limit and 256-input group capacity.
The admitted trial profile in that run was
`acc518ea9d35f6ef42d7b9cfa8f5430e99dba5e7c67097235306796ed9ef55fe`.

## Rejected await and uncaught guest TypeError

The [rejection witness](../../../../../endo/tests/ironhorse_authorized_child_delivery/scale/rejection.rs)
uses the same two backends and audits at both populations.
It adds an admitted TypeError input after A and before rejecting the suspended await.
The trusted root writes 73, queues two jobs and calls an undefined function.
The first job queues a third, so the published job payloads are `[31, 73]`, `[32, 73]`
and `[33, 73]` in order.
The exception and the effect after the failed call contribute no records.
The rejected await adds five ordered records.
The cold probe confirms the selected key and the saved write, then finishes the rejected
continuation with `[3]`, `[15]`, `[4]` and `[22]`.

A spends 13,803,786 raw units and 210 whole units at each size.
The TypeError input spends 17,057,680 raw units and 260 whole units.
The one-short reject settles 21,160,248 raw units before refusing at 324 whole units.
The exact retry spends 21,323,808 raw units and 325 whole units.
Private recovery replays A and the TypeError input once each, reproducing 30,861,466
raw units of guest work and charging 2,031,777,636,775 separate host recovery units.
SQLite loses the successful publication reply and reconciles the original attempt.

| Live values | Preparation inputs / commits | Group frontier | Final frontier | Collection raw / whole | SQLite slot pages |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 17 / 3 | 20 | 24 | 428,605,440 / 6,540 | 2 |
| 1,000,000 | 15,626 / 1,955 | 15,629 | 15,633 | 196,835,278,848 / 3,003,468 | 1 |

Notification costs 8,412,584 raw units and 128 whole units at both sizes.
Repeat notification costs zero and adds no records.
The cold probe costs 28,550,089 raw units and 435 whole units at both sizes.
After SQLite open, attachment, probing and publication read one indexed key and one Map
row, transfer 3,437 slot records and four chunk extents, and transfer the slot pages above.
The closed SQLite preparations occupied 663,552 and 212,082,688 bytes respectively.
A release run of the million-value case took 21.71 seconds.
Its persisted publication profile was
`c4f7fe3b67b7a4dc7044e49d78aeae65d7c9defe95c90634a3f37e71a51a512e`.
The timings describe separate builds and runs from the fulfillment debug measurements.

## Reproduce

The 1,024-entry case is in the regular `--m3` workflow.
Run the million-entry leg explicitly from the repository root with the same Cargo and
XS inputs as the native delivery gate.

```sh
cargo test --offline --locked --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery \
  scale::public_authorized_child_group_preserves_million_live_values \
  -- --exact --ignored --nocapture
cargo test --release --offline --locked --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery \
  scale::rejection::public_authorized_child_rejected_await_preserves_million_live_values \
  -- --exact --ignored --nocapture
```

Each scenario uses the same assertions for the compact and million-value inputs.
The [public-adapter physical-pruning comparison](authorized-consumer-pruning.md)
uses a separate prepared predecessor at both sizes and covers fulfillment, rejection
and the profile-6 terminal throw.
The [writer interruption test](populated-writer.md) covers both populations and both
SQLite commit outcomes on the guest TypeError and rejected-await history.
