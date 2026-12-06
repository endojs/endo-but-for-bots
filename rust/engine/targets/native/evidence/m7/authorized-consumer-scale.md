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
Pager, WAL and device reads remain separate measurements.

The single full debug run took 165 seconds, including 42 seconds preparing MemoryStore
and 68 seconds preparing SQLite.
The closed million-entry SQLite seed occupied 212,082,688 bytes.
Peak fill-group recovery reservation was 47,269,491,321,476 units on both stores with
the default 2,251,799,813,685,248-unit limit and 256-input group capacity.
The admitted trial profile in that run was
`acc518ea9d35f6ef42d7b9cfa8f5430e99dba5e7c67097235306796ed9ef55fe`.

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
```

Both test entries call the same matrix.
This slice leaves the populated rejection and uncaught-throw variants, interrupted
public-adapter writers at the larger geometry, and the high-level physical-pruning
fork open.
The [lower-level populated pruning witness](live-staged-recovery.md#physical-pruning-while-the-million-entries-stay-live)
has separate coverage.
