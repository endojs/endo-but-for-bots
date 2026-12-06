---
id: native-array-sparse-source-work
kind: registry
target: rust
depends: [native-array-item-attributes, native-delivery-accounting, native-delivery]
affects: [IH-ARR-SOURCE-1, IH-ACC-RECEIPT-1, IH-DLV-WORK-1]
---

# Measure sparse Array source discovery in M3

Measure one intrinsic-iterator `new Uint8Array(source)` under the ordinary M3
catalog, with declared length and present indexed entries held fixed.
Separate the work of locating the intrinsic iterator from discovering indexed
properties, admitting the destination and copying elements.

## Native boundaries

- In [`interp/natives/array.rs`](../../ironhorse-vm/src/interp/natives/array.rs),
  `array_can_snapshot_intrinsic_values` checks the iterator through
  `array_iterates_intrinsically` before checking indexed eligibility.
  Record pending intrinsic installation separately from the `next` and `@@iterator`
  lookups. Record whether the lazy `next` check actually ran.
- Eligibility walks named chains through `named_array_index_slots` when the
  receiver's compact map leaves a hole. Prototype accessors can also initiate
  shadowing probes from the receiver. In
  [`interp/natives/dispatch.rs`](../../ironhorse-vm/src/interp/natives/dispatch.rs),
  `typed_array_from_source` checks the byte-length cap and admits the backing store
  after eligibility and before `array_snapshot_index_values`.
- Capture clones the receiver's compact items and, while indices are missing,
  visits named slots again and merges relevant compact entries from prototypes.
  The destination copy iterates the declared length from the retained values.
  For a fully compact receiver, both named discovery walks are skipped after the
  same intrinsic guard, while the compact clone and element copy still run.
- The method guard uses `chain_resolves_native_data_method` in
  [`interp/enumerate.rs`](../../ironhorse-vm/src/interp/enumerate.rs).
  Its point lookups can scan and populate the derived, nonpersistent
  [`PropertyIndex`](../../ironhorse-vm/src/property_index.rs).
  Count cache synchronization, lookup and population reads within the guard.
  Discovery walks named chains directly.

## Published seed and measured entry

Publish each seed before measuring. Use `new Array(2)` with a compact value of
7 at index 0 and a hole at index 1. Vary the count of ordinary nonindex string
properties over 0, 32, 128 and 512. Put those properties on the receiver in one
family and on an ordinary prototype immediately above it in another.
In the prototype family, retain the intermediate object even at count 0 and
let it inherit Array.prototype. Pair each case with the same decoration and
prototype chain on a fully compact source with values 7 and 0.
Verify the length, compact entries, named numeric entries and prototype
depth during setup or in a separate readback.

Use the same verified conversion entry across the sweep, under the same
catalog and artifact identity. Read the retained source from a fixed binding,
call `new Uint8Array(source)` once and make a constant-size observation of
length 2 and values 7 and 0. Exclude seed, warmup and readback from both the
work counters and the measured delivery receipt.

Take independent copies of the published seed for the first conversion after
SQLite reopen and for a resident run after one conversion on the same source
owner. Confirm actual property-cache activity during measurement and report
page residency separately. Use MemoryStore as the reference for outcomes and
receipts, and label its run as reconstructed if it rebuilds the interpreter.
For each measured case compare full receipts and observations with observers
enabled and disabled, and across the reference and SQLite routes.

## Diagnostic acceptance

Use test-only observers to bracket intrinsic installation, both method
lookups, indexed eligibility, byte-length check and backing-store admission,
capture and element copy. Count named-slot visits before filtering, index
classifications, owner visits, compact entries copied or considered and
shadowing probes. Keep logical named-slot visits, physical arena reads and
slot-page loads as separate counters. In particular, the chain iterator can
read a slot for both its link and its classification.

Record active-delivery raw debit and gross debit deltas, metering checkpoints,
actual interruption polls and guest dispatches by phase. Measure polls where
they execute, independently of checkpoint entry. Report the largest number of
named-slot visits between polls, including the portions at phase boundaries.
Use an adjacent metering checkpoint and a separate positive poll control to
verify observability. Attribute any changes in receipt or outcome to the phase
where they occur.

For each sparse family and residency condition, subtract its zero-decoration
control. For each added property, expect one more logical named-slot visit in
eligibility and one in capture. Expect zero corresponding debit, checkpoints,
polls and guest dispatches inside those discovery walks on the current path.
Require zero named discovery visits in both phases for every compact control.
At fixed length, compare backing admission and copy independently, and report
guard scan and cache population costs separately from both discovery passes.
Account for any deviations with the observed native path and charging site.
Treat page loads and timings as contextual measurements.

Use the [Array source vectors](native-array-item-sources.md) for independent
checks on named and inherited data, shadowed and reachable accessors, and
capture before value coercion. Confirm the reachable accessor that changes
length takes the iterator route and is observed before conversion.
Run the overlong sparse-source fixture in
[`typed_array_source_length.rs`](../../ironhorse-vm/tests/typed_array_source_length.rs)
alongside the measurement. For its byte-length refusal, record the refusal
phase and require zero capture and element-copy work.

The experiment records baseline observations under the existing M3 schedule.
Optimization, pricing and persistence changes require separate experiments.
