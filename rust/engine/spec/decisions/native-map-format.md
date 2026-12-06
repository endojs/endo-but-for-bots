---
id: native-map-format
kind: decision
status: convention
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-QUIET-1, IH-WAKE-RELEASE-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1]
sources: [ecmascript, ironhorse-baseline]
---

# Admit a successor Map layout and cursor profile explicitly

## Decision

The proposed trial keeps schema 38 on its historical path.
Use a disposable, opt-in successor format with separate wrapper metadata,
owner-scoped point and order lookup, and independently addressable selected
bodies. Keep the collector's existing exact path and normal memory entry points.
Measure whether SQLite needs a separate B-tree partition by comparing isolated and
mixed candidates. PigIron's isolation evidence motivates the probe.
The target's actual measurements decide the physical design.

The closed two-scale fixtures, body isolation, idle work and committed host witness
qualify the bounded wake together. Fixed-width numeric observations cover the pilot.
The unchanged exact collector must trace the current logical Map view across restart.

## Alternatives

A warmed cache can preserve fast execution while still decoding unrelated bodies.
A storage layout that moves old records when opening places unbounded migration on wake.
A page that contains several object bodies can still be an exact collector unit if
the point path only accesses bounded metadata and the selected payload.
An explicit conversion admits a checked target while the original reader remains usable.

## Cursor adjudication

The pinned ECMAScript Map clear operation preserves the list for suspended iterators.
An unfinished iterator sees insertions after clear. Once a next call has completed it,
later insertions cannot reopen it.
The inherited `iterator_carry::resumed_cleared_cursor_stays_retired` expects an
unfinished iterator to be done after reinsertion. This inherited expectation is a
negative control for the successor profile. Review compatibility and keep historical
reading available when correcting the successor's memory and durable behavior.
A v38 snapshot can have encoded an active cursor as done after clear, so a converter
must never silently claim it can reconstruct whether that cursor had observed done.
For this milestone, leave incompatible histories on the legacy reader and refuse
conversion where cursor state is ambiguous. Validate an eligible offline fixture on a
disposable copy. Admit only validated ordinary IRON v38 without Map-iterator
records until a stricter known-compatible predicate is proved. Keep M3T1
schema 38 on its own reader and exclude it from conversion.
Any later request to convert incompatible histories requires a new
compatibility decision and evidence. Release migration requires separate authorization.

## Experimental tuple to freeze before execution

- Choose and record the new schema and physical discriminator, admitted meter and
  artifact tuple, limits, feature/build tuple and retained backend support.
- Choose a deterministic logical price for edits, clear, cursor steps and callback
  work, with checked overflow and receipt/rollback rules. Keep old meter meanings.
- Review the successor memory oracle's admitting profile. A future requirement to
  convert ambiguous historical cursor state needs a separate owner decision.
- Exercise authorized pin or export identity and lifetime through the existing consumer
  boundary. A new integration may persist authorization in the atomic tuple and rehydrate
  it as a reference. Keep the existing consumer responsibilities. Validate conversion,
  activation and forward-only recovery unless reverse conversion or replay is qualified.
- Record the scoped SQLite measurement mechanism and fixed non-collection budgets.
  Review provisional page ceilings against traces. Adjust them only by recorded
  evidence that retains the bounded search, body isolation and full-scan tests.
- Escalate a required VM or exact-collector replacement, incompatible legacy
  recovery, change to intrinsic identity, or mandatory migration before extending
  the production plan.
