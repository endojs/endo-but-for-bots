---
id: finalization-registry
kind: behaviour
prefix: FINALIZE
sources: [upstream:ecma262-finalization-registry-objects, upstream:ecma262-weakref-processing-model, upstream:ecma262-cleanup-finalization-registry]
depends: [persistent-weak-collections, heap-reclamation, turn, promise-jobs, closure-record]
---

# Persistent FinalizationRegistry

## Contract

The release profile admits the ES2025 FinalizationRegistry constructor, its prototype and
guest cleanup callbacks, alongside WeakMap and WeakSet.
The [constructor and methods][registry], [weak identity predicate][weak-key],
[reachability processing model][liveness], [cleanup operation][cleanup] and [job rules][jobs]
govern ECMAScript behavior.
The consumer orders two distinct replayable operations alongside ordinary deliveries.
Logical GC runs to completion and records eligibility without executing guest code.
A separate cleanup call runs guest finalizers from the eligible registrations.
The consumer owns the external message queue and may publish between calls.
A quiet vat remains asleep until the consumer submits an input.
Eligibility alone starts no delivery.
WeakRef and the proposed cleanupSome method remain outside the release surface.

A registration is a distinct cell owned by one branded registry.
It contains a weak target, an optional weak unregister token and a strong held value.
After logical target clearing, the cell has an empty target and is eligible for cleanup
while it remains registered.
Eligibility permits later selection by a cleanup input.
The following contract describes the logical input data.
The callback limit is a strictly positive integer.

```ts
export interface CollectionInput {
  readonly kind: 'collect';
}

export interface CleanupDeliveryInput {
  readonly kind: 'cleanup';
  readonly callbackLimit: bigint;
}
```

## Requirements

- **FINALIZE-SURFACE-1** — Install the canonical locked constructor and prototype using the
  ordinary intrinsic Function/Object prototype links and the selected manifest's descriptor,
  own-key order and protection rules.
  The constructor has length 1, an immutable own prototype property and the normal constructor
  link from the prototype. The prototype carries the standard String-valued @@toStringTag.
  The prototype is an unbranded ordinary object. The callable, nonconstructible methods are
  register with length 2 and unregister with length 1.
  A direct call fails with TypeError. With NewTarget present, check callback callability
  before reading its prototype through OrdinaryCreateFromConstructor.
  Use the ordinary fallback to the intrinsic prototype of the NewTarget realm.
  Initialize the new instance with an empty cell list, the active constructor's realm and
  a job callback for the supplied callable. Construction invokes no cleanup.
- **FINALIZE-REGISTER-1** — Check the receiver's cell slot first. A forged receiver, the
  prototype itself, or a Proxy wrapping a branded receiver fails without proxy dispatch.
  A branded object retains its slots through prototype changes and wrapper hardening.
  Validate the target with CanBeHeldWeakly, then reject SameValue(target, heldValue), then
  validate the unregister token. Omission and explicit undefined both mean no token.
  Accept all objects and symbols other than registered symbols for target and token, using
  the same identity and metadata rules as the weak collections. Use no coercion, unboxing
  or proxy unwrapping. A well-known symbol available through the manifest remains live.
  Held values may be any admitted guest value, including undefined and registered symbols.
  A distinct held object may contain a reference back to the target, and the target may
  equal the token. Append a fresh cell even for repeated identical registrations and
  return undefined.
- **FINALIZE-UNREGISTER-1** — Check the receiver brand before validating the token.
  A missing, undefined or otherwise inadmissible token throws TypeError.
  Remove every still-registered cell of that owner whose token is SameValue to the supplied
  token, including cells whose targets are already cleared. Return true iff any cell was
  removed. Other registries and cells without a token are unaffected.
- **FINALIZE-LIVE-1** — Include the cleanup callable, required realm and execution references,
  and held values of all remaining cells as strong edges from a live registry, including
  cells eligible for delivery. Trace ordinary closure, property and other strong edges
  from these values. A held value or callback that indirectly reaches a target can keep it
  live. A target or token field contributes no strong edge, and a registration contributes
  no reverse edge from its target to its owner. Use the complete root inventory and the
  WeakMap owner-and-key ephemeron fixed point over this extended graph. WeakSet membership
  contributes no strong edges. A registry reached through a WeakMap value must in turn trace
  its strong edges before any eligibility decision. Include any active cleanup job and its
  selected values in the execution root inventory.
- **FINALIZE-DISCOVERY-1** — Each logical GC input determines reachability against
  its exact pre-delivery logical state, including earlier quiescent deliveries staged in
  the current group. The consumer need not publish those deliveries first.
  Compute the complete strong and ephemeron closure and clear the targets with no live
  witness for all still-registered cells of live registries in that state.
  Preserve earlier eligibility for cells still registered on live owners.
  Eligibility does not root a registry. A registry found dead by this GC loses
  its registrations. Loss of a guest reference between GC calls does not by itself
  change the recorded eligibility.
  Validate weak tokens according to their role so an unreachable token can be reclaimed
  without a strong edge or future match.
  Honor ES2025 §9.9.3 atomic clearing, including corresponding WeakMap and WeakSet
  invalidations. Seal the changes atomically at successful collection completion.
  GC invokes no callbacks, starts no jobs and stages no external effects.
  A failed collection leaves the prior eligibility and earlier sealed inputs intact.
  Private discovery may use a pinned source and resume over bounded slices.
  A private proof can only contribute when verified against the exact input boundary,
  including its staged changes. Drive each internal slice to the next one until completion
  or failure. An incomplete proof never advances the frontier or certifies absence.
  Physical reclamation and precertification do not create eligibility, publish cleanup
  events, invoke callbacks or change the selection or guest fuel of the input.
- **FINALIZE-DELIVER-1** — A cleanup input carries a positive callback limit.
  Read the current eligibility indexes without starting collection or rediscovering targets.
  They reflect the latest completed GC and subsequent unregister and consumption edits.
  At the start of the delivery, select the registry that owns the first eligible cell.
  An empty certified selection completes without invoking guest code.
  Run one cleanup job for the selected registry and process up to that limit of its cells
  eligible at admission. Select each next cell from the current staged state and remove it
  before invoking the saved callback with undefined as the this argument and the exact
  held value as its sole argument. Use ordinary guest Call and preserve callable identity,
  wrappers, closure state and home compartment. Ignore the callback result.
  Unregister during the callback can remove cells before later selections.
  New registrations and targets that become unreachable during execution can qualify only
  at a subsequent logical GC. No cleanup input can be activated reentrantly.
  An uncaught guest throw ends the cleanup job and leaves consumed cells and earlier
  callback effects staged. Any host error reporting belongs to the control interface.
  Drain jobs enqueued by the callbacks under the existing job order before starting the
  next input. Other eligible cells remain available to later cleanup inputs.
- **FINALIZE-ORDER-1** — Give eligible cells a stable order by the logical order of GC
  inputs that cleared them, then by registration order across owners within the same input.
  Use that order to pick the registry for a cleanup delivery and to pick cells of that owner
  within the delivery. Persist the information needed to distinguish registrations and
  preserve their order through reopen. Under identical logical checkpoint history,
  ordered inputs with their limits, budgets and publication decisions, replay the same
  selections, callback outcomes, fuel and output. Physical sweep progress, proof completion
  time, restarts, cache state, storage traversal order and wall-clock timing cannot select
  work, authorize new inputs or advance the input frontier.
- **FINALIZE-DURABLE-1** — Persist the owner brand, realm, saved callable and closure state,
  each cell's identity and ordering information, held-value aliases, weak identities,
  eligibility and necessary job state in the exact admitted tuple. Validate both the
  authoritative records and required index companions under the existing wake and transfer
  contracts. Construction, cell edits, cleanup consumption, callback effects and any job
  progression participate in the existing delivery and publication rollback boundaries.
  On deterministic delivery exhaustion, restore its cells, callback effects, job state
  and staged output to the pre-delivery state. Group abort restores the last durable
  checkpoint. After lost acknowledgement, reconcile the publication marker before retry.
  Committed consumption cannot redeliver a cell after reopen. Unpublished execution may
  repeat, with output released only through the existing publication protocol.
- **FINALIZE-BOUNDS-1** — Qualify construction, register, unregister and delivery under the
  selected fuel schedule and cold-point and dirty-byte contracts. Use bounded selected
  owner, identity and ordering probes. Register processes only its operands and cell edits.
  Unregister uses an owner-and-token keyed matching range and charges only its indexed
  probes and matching cells, without reading unrelated cells or held payloads. Cleanup seeks
  eligible work in the specified order and reads only the selected cells and their held
  values. Frame selected payload sizes before loading them and charge matching work, selected
  bytes, index changes, validation and callback execution. Wake and ordinary guest methods
  require no maintenance or registry-wide scan. Discovery, clearing and index cleanup must use charged, resumable work
  without an unbounded fanout scan. Cached or precertified work must preserve the same
  logical accounting. Keep each GC and each cleanup delivery independently atomic across
  private work slices.

## Vectors

| Requirement | Input | Expected observation |
| --- | --- | --- |
| FINALIZE-SURFACE-1 | Direct call, bad callback with a trapping NewTarget prototype, subclass construction, and reflection on a locked realm. | Correct early TypeErrors, no premature prototype Get, branded subclass instance and exact intrinsic surface. |
| FINALIZE-REGISTER-1, FINALIZE-UNREGISTER-1 | Repeat a registration, use shared and distinct tokens, exercise fresh, well-known and registered symbols, and try target-equals-held and target-equals-token. | Exact validation order, identity semantics and removal of every same-owner token match. |
| FINALIZE-LIVE-1, FINALIZE-DISCOVERY-1 | Keep targets live only through callback capture, a held object's property, or a WeakMap ephemeron chain. Compare self-retaining ephemeron cycles and target-as-token cells without strong witnesses. Interrupt discovery and replace the source head. | Only targets without witnesses are candidates. An obsolete proof grants no clearing, cleanup or output. |
| FINALIZE-DELIVER-1, FINALIZE-ORDER-1 | Stage repeated registrations, complete GC and submit a cleanup input with a callback limit above one. Let a callback unregister another eligible cell, register a new target, schedule a reaction and throw. | The selected cell is removed before Call and passes its original held identity. The reaction runs before the next input. The cancelled cell is absent, the new cell does not join the batch, and remaining cells await another cleanup input. |
| FINALIZE-DURABLE-1 | Exhaust fuel after cleanup causes a write and stages output. Retry, lose the publish acknowledgement and reopen. | Exhaustion restores the original eligible cell and removes speculative effects. Reconciliation preserves the committed consumption and publishes only the original committed output. |
| FINALIZE-BOUNDS-1 | Repeat a cold register, unregister miss, and cleanup selection as unrelated history and the number of unrelated cells grow. | Logical work remains bounded by the selected operands, matching records and admitted per-step limits. |
| FINALIZE-DISCOVERY-1, FINALIZE-DURABLE-1 | Stage an unregister, drop the sole live reference to one registry, and edit a held object's strong reference to a target. Run GC without publishing the staged deliveries, exhaust its fuel and retry. Then call cleanup. | Selection reflects all staged changes. The removed registration and dead registry yield no callback. GC exhaustion preserves the prior deliveries. Retry computes the same eligibility. |
| FINALIZE-ORDER-1, FINALIZE-DELIVER-1 | Register a common unreachable target in A, B, A and B in that order. Run GC, publish and reopen. Submit cleanup with limit one, then publish and reopen. Submit more inputs with different positive limits and exhaust one after a callback. | GC clears the common target for both registries without callbacks. The first cleanup calls the first A cell. The next input selects B, whose oldest remaining cell precedes A's remaining cell. A batch stays with its selected owner and respects its limit. Reopen retains order and exhaustion restores all effects of that input. |

## Decisions

- The owner chose [consumer-scheduled cleanup](../decisions/finalization-delivery.md).
  Each GC and cleanup input follows the ordered [turn contract](turn.md).
- The [commit boundary](../decisions/commit-boundary.md) governs publication and rollback.
- The [native reclamation boundary](../decisions/native-reclamation-boundary.md) governs
  bounded maintenance and expected-head authorization.

## Native engineering reservation

The [opt-in native cell candidate](finalization-native68-cells.md) reserves Script profile
and checkpoint format 68, locked realm manifest v34, fuel schedule
`pigiron-script-work-68` and SQLite layout 5.
The candidate exposes synchronous guest operations through ordinary native Script once their
durable paths work.
Release admission requires the complete guest surface and cleanup path.

## Open questions

The [native successor](finalization-native69-cleanup.md) defines opt-in development
entry points, cleared-state storage and tariffs.
Release qualification and migration from active-only checkpoints remain open.

[registry]: https://262.ecma-international.org/16.0/#sec-finalization-registry-objects
[weak-key]: https://262.ecma-international.org/16.0/#sec-canbeheldweakly
[liveness]: https://tc39.es/ecma262/2025/#sec-weakref-processing-model
[cleanup]: https://262.ecma-international.org/16.0/#sec-cleanup-finalization-registry
[jobs]: https://262.ecma-international.org/16.0/#sec-jobs
