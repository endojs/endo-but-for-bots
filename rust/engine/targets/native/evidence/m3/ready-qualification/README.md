# Iterator readiness qualification

The [comparison](observed.tsv) covers the retained reader at `8aa6f7816` and the
readiness candidate at `541e3efac`.
Cold execution and private replay agreed on raw and gross debit, fuel refusal, name
floor, published bytes, and the later read after reopening.
For every nonempty iterator-using case, the candidate removed 822 armed intrinsic
surface visits and 140 armed global-roster queries.
Moving the proof to attach also added cold work.

## Cold stores and replay

The [probe](probe.rs) runs 24 paired cases on MemoryStore and reopened SQLite at
0, 1, 32, and 128 runtime names.
The three construction paths are a source-only iterator miss, an acquired `next`,
and an Array with its intrinsic iterator.
Every case starts from a published seed containing one pending runtime name.
The adapter relinks that old name before opening the measured delivery.
The two iterator-using paths parse the new names before preparation and then read
one existing computed key after construction.
That last read uses the ordinary installer and detects an implementation that merely
moves global catch-up work to the next computed access.

The probe funds the conversion, reopens the seed, and checks the actual first
one-short fuel refusal and a separate dispatch-limit refusal.
It then reopens the seed and stages the conversion at exact fuel.
A failed successor forces the adapter to reconstruct the committed seed and privately
replay the successful conversion.
The probe publishes that prefix, reopens it, and checks the guest's two-byte readback
of the retained count and value.
The published conversion emits byte 7 on every route.
The source-only miss carries its late names above the floor.
The acquired-`next` and Array paths advance the floor to the final name-table length.

## Work and controls

The instrumentation counts actual iterations of the five surface rosters and the global
roster, plus the proof's reverse-name queries and binding-history probes.
The table counts armed work during private replay and reports proof derivations in the
same phase separately.
General unarmed relink continues to use the retained installer, including the work
of draining the saved pending name.

The final candidate records one proof at fresh locked boot and one at each cold
attachment, including private replay.
Each proof performs 1,024 name queries and 70 history probes.
Even a source-only miss incurs this work on cold attachment.
The [intermediate comparison](intermediate.tsv) at `5c06ccc58` measured two proofs
per cold attachment.
The standalone delivery emit envelope enters the shared-evaluator restore entry even
with no evaluator rows.
That entry constructs a temporary reference machine.
The intermediate build derived a proof during that reference machine's lockdown before
the machine was marked shared, then derived it again for the actual attached machine.
The final build keeps the second proof only.
These are operation counts, with no elapsed-time or overall cold speed claim.

The [controls](controls.txt) record the following observations.

- Disabling the fast-path action after a successful proof restores 822 armed surface
  visits and 140 armed global queries while preserving the receipts and output.
- Bypassing the proof and always taking the fast path fails the unlocked
  [pending-method witness](unlocked.rs).
  It emits byte 7 where correct execution installs the pending `Map.prototype.get`
  and emits byte 31.
- The cancellation injection fires at the next existing delivery check after
  acquired-iterator preparation.
  Both revisions and the disabled variant observe cancellation at check 897
  with raw and gross debit 23,097,432.
  The published seed survives and retry publishes byte 7 at frontier 2.
- Cold MemoryStore histories with no extra state, 96 retained closures, or 384
  retained objects admit the same number of proof queries.
  Their nested constructor sees a deleted and replaced guest `next`, preserves
  the receiver, and emits `[7,1,3]` on both readers.
- The retained reader opens its actual SQLite history at frontier 1.
  The instrumented candidate reader refuses that history at the SQLite open boundary
  because the publication profiles differ.

The [historical-layout probe](fallback.rs) reconstructs actual accepted native
containers holding a duplicate `all` spelling or a lower installed-names floor.
Restore declines the proof on both layouts.
After ordinary relink, the next constructor acquisition still runs the ordered
installer for the fresh name.
The canonical control uses the proof, and all three cases produce the same guest
result and debit.
The [trace](fallback-observed.txt) records 822 surface visits and 140 global queries
for each historical layout while the canonical path skips both rosters.

## Reproduction and scope

Use an Endo checkout with the pinned revisions, Rust 1.91.1, the locked offline Cargo
dependencies, and the generated XS bootstrap bundles.
Use a fresh results directory for the paired run.

```sh
packet=rust/engine/targets/native/evidence/m3/ready-qualification
results=$(mktemp -d)
"$packet/run.sh" retained "$results"
"$packet/run.sh" candidate "$results"
python3 -B "$packet/summarize.py" "$results"
python3 -B "$packet/summarize.py" "$results" candidate controls
"$packet/run_fallback.sh"
```

Use a second fresh results directory and substitute `intermediate` for `candidate`
in both commands to reproduce the historical comparison and
[controls](intermediate-controls.txt).

Only disposable copies receive the source sensors and two adverse controls.
Because adapter compatibility fingerprints VM sources, the cross-reader refusal also
binds those measurement copies and provides no evidence for an upgrade or migration.
The cancellation injector sets the host flag at an existing check and introduces no
new guest charge or polling point.
The measurements cover the named cases, and the proof and installer counters exclude
hash-table bucket probes, allocation, loading, and wall-clock deadlines.
The historical-layout probe uses native snapshot containers and standalone delivery,
with SQLite publication and private replay covered by the canonical matrix.
The earlier [installer work evidence](../installer-work/README.md) measures actual
property placement during relink.
The new probe does not inject an allocation failure partway through a required
installation or exercise identifier exhaustion in the candidate.
The fallback's deterministic price and interruption bounds remain open.
