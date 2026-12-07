# Public Endo pruning with the object-keyed Map still live

The [pruning witness](../../../../../endo/tests/ironhorse_authorized_child_delivery/scale/physical.rs)
uses the public Endo consumer on M6A1 SQLite at 1,024 and 1,000,000 distinct live
object values.
An authorized guest clear retires the two-row seed and reinserts the same object key
and values into the next generation.
Ordinary deliveries fill that generation and register a separate weak target.
A funded control and both retry arms start from copies of the same closed database
after preparation, with one populated generation and two genuine retired rows.
The pre-copy check requires a checkpoint with no WAL frames.

An independent read-only SQLite query verifies that the first two rows of the live
generation have the same key and value references as the retired seed.
The public store's detached `prune_retired_map_rows` removes the older ordinals in
one-row calls that return 1, 1 and 0 at each size.
After each call the reader verifies the exact remaining retired rows and the first
two live rows.
The committed head, input frontier, allocator manifest, small-state hashes and
logical retained quota stay fixed.
The deferred arm keeps both old rows through the final probe.
Five complete read-only audits at each size match the ordered live keys and distinct
value references before the fork, after pruning or deferral, and after both histories
finish.

Each one-short B attempts 7,001,301,560 raw units after settling 7,001,138,000.
The consumer rebuilds A once in private, charges 908,423,803,905 recovery units and
completes B at exactly 106,831 whole fuel.
Both retry arms publish the same transition digest and ordered effects.
The group advances the closure's capture once and preserves the selected guest key
while a newly created object with the same marker misses.

| Live values | Prepared input frontier / revision | Group input frontier | Final input frontier | Collection raw / whole fuel |
| ---: | ---: | ---: | ---: | ---: |
| 1,024 | 18 / 4 | 20 | 24 | 428,605,440 / 6,540 |
| 1,000,000 | 15,627 / 1,956 | 15,629 | 15,633 | 196,835,278,848 / 3,003,468 |

After collection, the separate notification spends 8,412,584 raw units and 128 whole
fuel and emits the child callback and its job.
Repeat notification costs zero and adds no records.
After a new SQLite attachment the guest probe spends 26,794,601 raw units and 408 whole
fuel, verifies the same key, child capture, aliased bytes and cleared target, then
completes the retained await.
Each branch at each size asserts exactly one indexed key lookup and one Map row.
The probe also asserts the same fixed caps as the
[populated adapter witness](authorized-consumer-scale.md): at most 4,096 slot records,
4,096 slot projection rows, two full slot pages and four chunk extents.
These logical counters cover resume, delivery and publication after raw SQLite open.

The compact test took 3.64 seconds.
The million-value test took 142.54 seconds, with 64.48 seconds for the 15,625 fill
deliveries.
Both were debug runs using `b6747b3c0` and the witness at `df11a8639`.
The 1,024-entry case is in the regular `--m3` workflow.
Run the dedicated million-entry leg from the repository root with the same assertions.

```sh
cargo test --offline --locked --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery \
  scale::physical::public_pruning_preserves_million_object_key_history \
  -- --exact --ignored --nocapture
```

This comparison covers the populated fulfillment arm and two retired rows.
The [lower-level pruning witness](live-staged-recovery.md#physical-pruning-while-the-million-entries-stay-live)
and the [larger retirement witness](shared-child-pruning.md) exercise separate histories.
Separate [populated rejection histories](authorized-consumer-scale.md#rejected-await-and-uncaught-guest-typeerror)
cover the uncaught TypeError and rejection at both populations.
The [small explicit-throw witness](authorized-consumer.md#explicit-terminal-root-throw)
exercises profile 6 and checks refusal across the two history identities.
Named release profile compatibility and physical pager and device work remain open.

## Populated rejection and explicit terminal throw

At both 1,024 and 1,000,000 distinct live values, each throw kind gets its
own history and matching funded, deferred-pruning, and physically pruned copies
of the same checkpoint.
The deferred and pruned copies must recover the same accepted input prefix on
a one-short rejection, retry at the funded whole allowance, and publish one
batch with identical ordered effects and transition digest.
The literal terminal throw also exercises one-short refusal and exact retry of
the throw itself before the rejection recreates it during prefix replay.
The staged effects include the root write of 73 observed by both sibling jobs
and by the nested job, in that order.
The cold probe must observe that write, the selected key and child state, the
cleared weak target, and the retained rejection value of 22.
The existing 1, 1, 0 one-row pruning bound, independent live-row audit, and
cold-read caps apply to both throw kinds at both populations.

Both rejection histories charge the same settlement receipt, 21,323,808 raw
units and 325 whole fuel, and settle 21,160,248 raw units at one short.
In the TypeError history the accepted throw costs 17,057,680 raw units and
260 whole fuel.
The terminal throw costs 16,630,672 raw units and 253 whole fuel.
Its one-short attempt settles 16,467,112 raw units, replays the prefix's single
13,803,786-raw delivery, and charges 908,423,803,905 recovery units.

| Rejection prefix | Replayed raw | Recovery units |
| --- | ---: | ---: |
| Child delivery and uncaught TypeError | 30,861,466 | 2,031,777,636,775 |
| Child delivery and profile-6 terminal throw | 30,434,458 | 2,003,788,062,107 |

| Live values | Prepared frontier | Group frontier | Cold probe frontier | Collection raw / whole fuel |
| ---: | ---: | ---: | ---: | ---: |
| 1,024 | 18 | 21 | 25 | 428,605,440 / 6,540 |
| 1,000,000 | 15,627 | 15,630 | 15,634 | 196,835,278,848 / 3,003,468 |

Both probe receipts cost 28,550,089 raw units and 435 whole fuel.
Before sparse slot publication, each cold probe read one indexed key and one Map row,
3,437 full slot records,
and four chunk extents.
The compact runs read two slot pages and 302 slot projections after TypeError
or 300 after terminal throw.
The million-value runs read one slot page and 174 slot projections after
TypeError or 172 after terminal throw.
The compact matrix finished in 3.42 seconds with Rust 1.91.1 in debug mode.
The million-value matrix finished in 344.38 seconds.
The TypeError history took 171.23 seconds, including 71.69 seconds for filling.
The terminal throw history took 173.05 seconds, including 80.29 seconds for
filling.

```sh
cargo +1.91.1 test --offline --locked --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery \
  scale::physical::public_pruning_preserves_million_root_throw_rejection \
  -- --exact --ignored --nocapture
```

At revision `681f56579`, the native release tests at one million entries observed one
key read, one Map row, four chunk extents and zero full slot pages for the final
probe with pruning performed or deferred.
The fulfillment history read 3,474 exact slot records.
Both rejection histories read 3,477.
SQLite reported zero full-scan steps for these probes.
