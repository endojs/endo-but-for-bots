---
id: native-map-pilot-harness
kind: registry
target: rust
depends: [native-selective-wake]
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1]
---

# Numeric point pilot observation interface

The check writer submits declarative seed and probe inputs. This is a test interface
independent of internal Rust and consumer APIs.

- `seed(size, fixedWidthNumberKeys, markerAssignments)` creates one committed
  native Map and ends the seeding process. Expected marker assignments are kept
  by the check writer outside the probe.
- `probe(seedCopy, selectedNumber, arm)` runs one ordinary guest Map lookup in a
  fresh process over a disposable committed copy. Arms are stock, candidate and
  applicable trace-sensitivity controls. Report the scalar marker or missing,
  or an explicit operational failure independent of a miss. The fixture permits
  scalar return here; committed output belongs to the complete wake.
- `observe()` yields immutable raw trace and result records for the complete run.
  Each event gives run, layer, phase from pre-open to after close, operation,
  purpose, row or page class and identity, bytes transported and examined,
  acquisitions and cache revisits, expanded bytes, key inspections, entry
  reference materializations, selected and unrelated payload accesses,
  staging and writes. Record full-scan steps, directory and scratch work, peak
  memory, timing, exact build tuple and counter configuration separately.
  A trace-equivalent alternative must expose the same bounds for each class.

Run first/middle/last/random hits and interior/outside misses independently at
both sizes. Require the selected marker record, correct result, one logical
search, zero unrelated payloads/full scans/collection staging or writes, and
the scoped ceilings with frozen fixed budgets. Re-register the stock COLL,
preload, publication scan, repeated probes and co-resident page controls.
The checker receives the normative nodes, vectors and this interface and derives
its own expected markers and verdicts. No pilot result covers durable mutation,
identity-key admission, the cold guest identity follow-up or the complete M3 consumer path.
