# Pending intrinsic installation during iterator acquisition

The acquired iterator's `next` lookup reaches the pending intrinsic installer during an
admitted D2 delivery even when native `next` is already installed.
The installer advanced the persisted name floor when fresh names were pending.
Every measured installer call accounted for zero raw debit, zero gross debit, and zero
interruption polls.

## Inputs and results

The [probe](probe.rs) boots deterministic IronHorse with `lockdown()` and seeds one
unrelated runtime name using `JSON.parse`.
The saved image carries that name above its installed-names floor.
Each run reconstructs the image and relinks the entry.
Relink considers the saved name before delivery admission.
The entry compiles without a `next` atom.
The locked boot already assigned `next` ID 76 and considered all 18 fixed dependency
spellings before any measured delivery.

The probe creates 0, 1, 32, or 128 fresh JSON property names during the armed delivery.
In the acquired-`next` case, the source iterator method parses the JSON before returning
a native Array Iterator, and the conversion checks that it reads byte 7.
The controls convert an ordinary array-like object and an Array with its intrinsic
iterator.
Each case runs with ample fuel and again from the same reconstructed image at exact fuel.
Both runs produced identical receipts, gross debits, and successor snapshot bytes.

| Path | Installer calls | Floor increase inside delivery | Installer raw / gross / polls |
| --- | ---: | ---: | --- |
| Ordinary source, absent `@@iterator` | 0 | 0 | 0 / 0 / 0 |
| Acquired ordinary `next` | 1 | Number of fresh JSON names | 0 / 0 / 0 |
| Intrinsic Array readiness control | 1 | Number of fresh JSON names | 0 / 0 / 0 |

The cumulative counters in [observations.txt](observations.txt) include whole-delivery
work on the `delivery` lines and installer-only deltas on the `install` lines.
The installer trace covers its full call, including the incremental surface pass and
the per-environment global catch-up check.
The trace records ordinary positional name tables and a recorded global binding history.
No relevant name or standard global binding was newly installed in these cases.

## Reproduction

Run from an Endo clone with the engine's Rust toolchain and its locked Cargo dependencies
available locally.
The original run used Rust 1.91.1 with deterministic math enabled.

```sh
python3 -B rust/engine/targets/native/evidence/m3/iterator-pending-install/reproduce.py
```

The runner exports the engine at [the pinned base](base.txt) to a temporary directory,
applies the [counter instrumentation](instrumentation.patch), and compares the trace byte for byte
with the saved observations.

## Remaining accounting work

This witness covers canonical standalone state rebuilt from the native snapshot container.
It does not exercise SQLite publication replay, shared environments, positional duplicate
spellings, or accepted images with unrecorded global bindings.
Earlier [pending-name work](../README.md#bounded-queries-for-pending-names) gives fixed
query counts for the ordinary fast path.
The next measurement should separate the trigger and roster queries, global catch-up, and
property placement before setting prices or deciding whether iterator acquisition can
avoid whole-installer work.
Any readiness shortcut needs to account for restored names above the floor and preserve
the ordered dependencies and binding-history repair in the
[source work registry](../../../../../spec/registries/native-combined-source-work.md#pending-intrinsic-name-classification).
