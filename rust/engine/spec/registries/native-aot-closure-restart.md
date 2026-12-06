---
id: native-aot-closure-restart
kind: registry
target: rust
depends: [native-verified-artifact, native-compartment-restart]
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-AUTHORITY-1, IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FUEL-1]
---

# Restore verified closure code and state

This is the same-environment restart gate from the
[portable closure trial](native-aot-closure-trial.md#restart-gate).
Use a compiler-free loader with the pinned trusted boot and exact source catalog.
Keep the snapshot restore provisional until the artifact and callable bindings pass.
The portable wire, ordinary compiler, and legacy snapshot reader retain their existing roles.
Child compartments and suspended frames belong to the later combined witness.

## Executable linkage subgate

Open the selected checkpoint under its existing compatibility and publication checks.
Resolve each required artifact through the trusted catalog, freshly verify its envelope
under the existing work and scratch caps, and require exact agreement among the artifact
digest, context, Script entry zero, and source binding.
Treat artifact lookup and verification as separate from subject fuel.
Include the verifier-derived entry intervals and capture descriptors in the restart check.
Apply the packet's aggregate cold-open caps when more than one artifact is required.

Use the restored authoritative positional name table in its stored order.
Resolve each canonical artifact name to its first existing position, using the existing
linker's first-position semantics for shared or duplicate spellings.
Use the one-based position as the linked ID and preserve the reserved ID zero.
Artifact symbols still obey the portable atom's duplicate and encoding rules.
The restored table may have a different order than the artifact atom.
A missing name refuses recovery.
Reuse the opcode relocation rules across the full unlinked artifact, including all nested
body operands, then compare the entire result byte for byte with the selected linked segment.
Leave the restored table, cache and segment bytes untouched.
A tiny artifact needs scratch proportional to its own symbol set and code, with a scan of
the restored name table when necessary.
Charge or report the restore-specific work separately from verifier and subject totals.
For this fixture, cap the retained segment's callable roster and any single ordinary
own-property chain inspection at 4,096 items.
These are provisional harness limits for bounded admission, well above the measured
five guest function bodies and their two properties per result object.
Check the roster length before allocating the binding rows, borrow the retained code
and compare the segment once for all its functions.

Guest function rows carry compact segment indices, body offsets and lengths.
Check each bound row against the verified **non-root** entry for that owner, requiring the
exact start and exclusive end, and reject a mismatched segment or duplicate owner record.
An in-range body with valid instruction widths can still name the wrong entry.
The trial binding must distinguish two same-length sibling entries, including ones with
equal capture counts.
Use actual snapshot segment remapping when binding an owner to its retained artifact.
Serialization order and allocation order alone do not identify a callable entry.

Test a successful read-only compare with non-identically ordered names, a duplicate spelling
where the linker first selects the earlier position, and corruption localized to a nested
symbol operand.
Independently test a missing name, missing artifact, substituted artifact, wrong catalog
entry, wrong body start or length and an exact but wrong sibling entry.
A refusal must precede returning an executable restore or dispatching the next guest Script.
Exercise a correct retained byte sequence too, so a blanket refusal cannot pass.
Passing this subgate establishes executable linkage and exact entry bindings.

## Bind the restored callable graph

Use the existing FunctionStateSnapshot and heap arena.
Its segment bytes and function rows represent executable storage.
The rows' closure environment and home fields and the arena edges represent the concrete
state, including shared cells.
RestoreSession's generic shape and instruction-width checks are necessary for these rows.
They do not establish artifact identity, the admitted function entry, or capture provenance.

At successful publication bind the verified artifact and entry to each trial callable owner
and to the concrete capture references in verifier target order.
The consumer and store maintain one authoritative history.
Commit the binding as part of that same trusted local publication and read it at the
selected checkpoint.
Resolve the artifact and exact source binding through the existing trusted catalog.
The trusted local store supplies the published identity of each concrete function and cell.
Keep the binding tied to checkpoint-owned IDs if the snapshot preserves IDs, or carry the
same remap as the rows when publication changes those IDs.
The trial may restrict the binding to an exact known rooted graph and its retained segment.
Check each published root and callable edge used by the driver.

For each bound function, inspect the arena capture chain in the same order as
retrieve_closures, from the environment through its behavior record to each stored capture.
Require the exact layout, ordered count, slot flags and kind expected by the selected entry.
Require a live mutable cell reference for each of the admitted mutable lexical captures.
Match these references to the concrete published cells and check their verifier-derived
source relations across sibling captures.
An imported capture continues to name the original cell.
A same-valued cell from another activation fails the binding.
A rooted alias must point at the same callable owner as its original property.
Require the selected root as the effective global environment for these functions.
A standalone VM uses the current root when the function's global environment is null.
FunctionRow.home records the callable's home object and is a separate field from its
global environment. Preserve and check both representations where they apply.
Pass the validated rows through ordinary restore and ordinary guest dispatch.

Exercise a wrong-order or wrong-count capture layout and a same-shape capture that points to
the other activation's still-live cell.
Exercise wrong home and root alias bindings as independent controls.
Use structurally valid adversarial rows where practical so failure demonstrates the
additional restart checks.
Do not expose a provisional machine or write durable state on any refusal.

## Rooted execution witness

Compile the ordinary
[seed](../../targets/native/fixtures/native-aot-closure-restart/ordinary-seed.js) and
[invocation](../../targets/native/fixtures/native-aot-closure-restart/ordinary-invoke.js)
before the loader runs.
The portable rooted seed and the later driver require additional admission coverage beyond
profile 2's numeric closure grammar.
Specify all newly admitted instruction and value transitions under an explicit trial
profile before accepting portable bytes.
A pinned trusted driver can exercise guest calls during incremental testing if its exact
compiled code, symbol atom and source are pinned and checked independently of restored
inputs.
Record that case as a restored-callee witness with trusted driver; it leaves portable
admission of the driver outstanding.

Boot, run the admitted seed and publish at quiescence.
Run one invocation on the uninterrupted successor and on a separate fresh-process reopen
of the same predecessor.
The invocation must reach the restored functions by ordinary guest property lookup and calls.
It checks the alias and callable distinctions, read-after-write visibility within each
activation, isolation across activations, and home-sensitive reads after a global write.
Check both ordered emits, [1, 1, 1, 1] followed by [47, 47, 8, 48, 47, 8, 51, 51].
Record ordinary and candidate raw fuel, dispatch counts and ordered effects under the native
delivery schedule, with compilation, boot, lookup, verification and reopen reported separately.
Verify the candidate has no linked compiler dependencies or enabled runtime compiler service.

Use the existing delivery and checkpoint path to test provisional execution.
Observe the funded receipt independently, then run with its exact whole fuel allowance and
one whole unit less.
On the baseline native delivery schedule the allowance is the settled receipt raw shifted
right by 16. Compare exact raw fuel independently of the allowance.
The short attempt must not publish effects or advance the durable checkpoint.
In addition to the one-short control, choose a short budget that demonstrates accepted
provisional work before refusal if one-short exhausts before the first mutation.
Discard the provisional session and reopen the same predecessor.
The funded retry must produce the original identity and value observations with the same
receipt and ordered effects.
Compare the durable head, token, frontier and effects before and after the short attempt where
the selected store exposes those fields.
