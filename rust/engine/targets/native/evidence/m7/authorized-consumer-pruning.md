# Public Endo pruning with the object-keyed Map still live

The [compact witness](../../../../../endo/tests/ironhorse_authorized_child_delivery/scale/physical.rs)
uses the public consumer on M6A1 SQLite at 1,024 distinct live object values.
Its authorized guest clear retires the two-row seed and reinserts the same object key
and values into the next generation.
Ordinary deliveries fill that generation and register a separate weak target.
The complete preparation publishes 18 inputs in four transitions.
The seeded group starts from a closed database with one live generation and genuine
retired rows.

The public store's detached `prune_retired_map_rows` removes the two older ordinals in
one-row calls with results 1, 1 and 0.
An independent read-only SQLite query observes the exact remaining retired rows after
each call.
The committed head and input frontier, allocator manifest, small-state hashes and
logical retained quota stay fixed.
Both copies retain the same ordered object-key and value references in the active generation.
The deferred arm keeps both old rows through the final probe.
The pre-copy check requires a closed SQLite checkpoint with no WAL frames.

A funded SQLite control and both retry arms begin at the same prepared predecessor.
Each one-short B attempts 7,001,301,560 raw units, after settling 7,001,138,000.
The consumer rebuilds A once in private, charges 908,423,803,905 recovery units and
completes B at exactly 106,831 whole fuel.
Both resumed groups commit at input frontier 20 with the same transition digest and
ordered effects.
The group advances the closure's capture once and preserves the selected guest key
while a newly created object with the same marker misses.

Both arms then publish a logical collection for 6,540 whole fuel.
The separate notification spends 128 and emits the child callback and its job.
Repeat notification costs zero and adds no records.
After a new SQLite attachment the guest probe uses 408 whole fuel, verifies the same
key, child capture, aliased bytes and cleared target, then completes the retained await.
It transfers one Map row and meets the fixed logical slot, page and extent bounds
from the [populated adapter witness](authorized-consumer-scale.md).
Both histories finish at frontier 24 with the same live keys and distinct references.
The compact test took 3.64 seconds in a debug build at `b6747b3c0` plus this witness.

The 1,024-entry case is in the regular `--m3` workflow.
Use the same preparation and assertions for the dedicated million-entry command
from the repository root.
The million-entry public pruning result is pending.
The [million-entry lower-level pruning witness](live-staged-recovery.md#physical-pruning-while-the-million-entries-stay-live)
has already passed through the public store and VM session APIs.

```sh
cargo test --offline --locked --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery \
  scale::physical::public_pruning_preserves_million_object_key_history \
  -- --exact --ignored --nocapture
```
