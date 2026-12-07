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
Rejection and explicit root throw after physical pruning, named release profile
compatibility, and physical pager and device work remain open.
