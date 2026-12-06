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
