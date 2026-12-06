---
id: native-recovery-relink-work
kind: registry
target: rust
depends: [native-recovery-admission-work, native-reconstruction-failure, native-delivery-accounting]
affects: [IH-DLV-STAGE-1, IH-DLV-IDENTITY-1, IH-DLV-ROLLBACK-1, IH-DLV-WORK-1]
---

# Relinking a delivery against an existing name table

Applying an already compiled script to a durable realm remaps the artifact's name IDs to
that realm. Private replay performs the same operation before guest metering.
The [admission comparison](native-recovery-admission-work.md) holds artifact sizes fixed
while varying retained closures. Add unrelated durable names independently of the artifact
to measure the work of relinking.

## Cancellation at submission

Stage a successful input before setting a cancellation flag on its successor.
Measure work through the first signal check separately from rollback and restoration.
Include a valid artifact introducing a spelling at a reverse-table growth boundary,
and controls for a wrong ordinal, unknown entry, unrepresentable fuel and VM admission
failure. Report guest dispatches, work done by the linker, the error returned, committed
output and whether the earlier private prefix survives. Check a later funded submission.
An optimization retaining a historical profile must preserve its admission precedence
and rollback behavior. Exercise an already-set flag and a signal arriving during relink
separately. The [baseline comparison](../../targets/native/evidence/m3/prelink-cancellation/README.md)
establishes the already-set case for standalone native delivery.

## Explicit observations

Publish seeds with the same bindings read by the measured script, then vary unrelated
historical names and the position of referenced names in the table.
Run the same artifact against each seed. Include an all-known, nonaligned artifact, an
artifact introducing a name, and repeated occurrences of a novel spelling.
For each, relate the emitted bytes, receipt, published frontier and retained prefix after a
refused successor to an independent functional control.
Count historical name entries copied, historical entries examined for lookup, artifact
lookups, append operations and any full rebind separately.
Report the number and size of store reads or restored sections separately from these
in-memory operations. A backend API read count alone cannot establish physical disk I/O.

On a positional, non-exhausted table, an all-known, nonaligned artifact must be relinkable
without copying the historical table or linearly searching it for each artifact name.
Measure both a warm delivery and the same delivery during reconstruction.
Record any costs proportional to historical names when growth forces a rebind.
Neither a change of guest fuel nor a new catalog selector is required to improve this
pre-execution lookup.

## Existing behavior to preserve

- When an artifact name occurs more than once in the forward table, nonaligned relinking
  uses its first position. The aligned-table shortcut preserves existing positional
  operands. Include a restored duplicate table and a rebind whose historical reverse map
  no longer agrees with the first forward position.
- Resolve repeated new artifact names to one new ID, in first occurrence order. Remap
  references inside nested code as well as top-level code, and preserve the zero sentinel.
- Preserve the point at which a refusal can have mutated the realm. Exercise a malformed
  nonaligned artifact, capacity pressure from novel names, and a joint refusal for novel
  names and fresh template sites. Verify the durable prefix and retry outcome.
- Preserve the shared-binding prepass, initial intrinsic installation, template site
  allocation order, and pending-name installation on successful paths.
  Check a previously deleted binding and repeated execution of a tagged template.
  A restored duplicate spelling and a latched name-space exhaustion are distinct from
  a normal positional, non-exhausted table.

When qualifying a change, distinguish searched entries from hash probes and bytes read
within a name. Record any fallback that still depends on historical table length.

## Extending a positional table

The [native relinking control](../../ironhorse-vm/tests/fixtures/delivery_relink.rs)
records a full historical copy and one full rebind when the five-name artifact introduces
one new spelling. An artifact with four known names copies zero entries.
The [computed property experiment](../../targets/native/evidence/m3/computed-key-install/README.md)
also records 822 surface visits and 140 global visits during script relink before the
guest meter is armed. These are distinct from later visits during a guest operation.

On a nonempty positional table with room to grow, a fixed set of novel names should
extend the forward table and reverse lookup without rebuilding either from every
historical spelling. Cover normal and instrumented release builds.
Compare a first append with spare capacity, an append crossing an allocation or hash-table
growth threshold, and repeated appends. Count copies of spelling bytes, moves of existing
entries, hashing and resizing, including work in library collections. Distinguish a
capacity-growth event from a full rebind on every first use of a new name.
Account separately for publication serializing a dirty name section, cold attachment
reconstructing that section, and the pre-execution install pass.

Compare the prior reader and revised reader on fresh matched histories. Vary historical
name count and historical spelling byte length independently while fixing the artifact.
Include repeated new names, nested bytecode and a new name containing an unpaired UTF-16
surrogate. Preserve forward order, all reverse IDs, every special-name cache used by the
interpreter, the installation floor and allocation order of template sites.
Exercise a special name previously introduced by a runtime operation and a database with
an admitted duplicate spelling or a stale inverse mapping. A fresh empty machine and
shared environments also need their existing initialization and binding behavior.
Compare memory and SQLite publication and cold reopen, an exact-fuel delivery, its first
one-short refusal and private replay after a failed successor.
An artifact rejected before name extension leaves the previous prefix usable. A failure
after extension follows the existing reconstruction rules.

If a valid prepared-surface proof is used at relink, verify zero roster visits in the
proved case and preserve owed installation when the proof fails, including restored
lower floors and an environment with missing global bindings.
A forced historical rebind should restore the historical-work counters. An unconditional
skip of a necessary install must change an independent guest or state observation.
