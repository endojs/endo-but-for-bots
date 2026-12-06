---
id: native-map-pin-publication
kind: registry
target: rust
depends: [native-durable-map, native-publication, native-selective-wake]
affects: [IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-PUB-OUTBOX-1, IH-DLV-ROLLBACK-1, IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-RELEASE-1]
---

# Proposed M4H1 committed object handles

This is a review draft.
The [recovery handoff](../decisions/native-pin-recovery.md) remains open.
Keep the profile inactive until its wire vectors, limits and independent checks are frozen.

Extend the [reference trial](native-map-reference-publication.md) with the
[authorized root operation](../decisions/native-indexed-publication.md).
A pin gives the trusted consumer a way to put the same guest object into an authorized
later delivery without repeating a Map search.
It is independent of emitted bytes, the entry's completion value and any lease on a store.

## Scope and lifetime

Admit one exclusive consumer and one standalone realm per fresh disposable history.
Store the nonzero 16-byte owner domain supplied at bootstrap and an immutable 16-byte
history identity derived from the fresh initial commit token.
Keep the owner and realm fixed throughout the history.
A restored backup carries the same scope. The owner keeps one active history.
Separate writable forks, imported handles, sharing and change of owner are out of scope.

Use a fresh M4H1 application ID and IH-M4H-1 signature with the exact program profile.
Bind the new packet, role catalog, prices and ceilings in addition to the M4R1 contracts.
Reject other attachment modes, migration and portable image paths.
Earlier profiles keep their original fingerprints, service vocabulary and acceptance rules.

The consumer supplies a nonzero u64 name for a new pin.
Never accept a name twice within a committed history.
A confirmed handle consists of the scope, name and originating publication head.
An offered name grants no access.
Authorization comes from the trusted consumer and entry catalog.
Reject a mismatched scope or role before lookup.
Use one request per input, at most two selections per group and 16 lifetime pins.
Two selections let a failed suffix follow a successful selection.
Sixteen bindings exercise multiple publications and an exact boundary in a small fixture.
These are disposable trial limits. No release, expiry, integer wrapping or replacement.
A future consumer policy must separately govern release and retention.

## Delivery

Every catalog entry has exactly one role.
Plain inputs cannot invoke the service.
Select supplies a fresh name and permits exactly one call to `pin(value)`.
Resolve supplies a confirmed handle and permits exactly one call to `pin()`.
The former returns undefined and the latter returns the actual object.
Resolve starts on a clean, confirmed head with no private prefix.
It is a normal metered input and can change guest state and emit output.
Deliveries may invoke the service in a runnable job.
Close the grant and remove all transient host references when the delivery ends.
Guest code may retain the object by ordinary means.
Capturing the function grants no access on another input.

Install one fixed native service only for this profile.
Lockdown and initialization have no grant.
Require exact arity and a live guest reference for selection.
Use the detached reference and stable instance index.
Do not coerce the operand or inspect its properties or invoke proxy traps.
A missing call at quiescence, second call, wrong role, wrong arity or primitive operand
refuses the input even if the guest attempts to catch it.
An ordinary throw after valid use still follows the delivery contract.
Admission failure leaves the prefix untouched.
An execution refusal reconstructs the accepted prefix and discards the failed suffix.
Operational errors, cancellation and timeout retain their existing group semantics.

Charge one additional 16,384 raw units per valid service call, matching the existing
fixed-width point lookup unit. Check before staging or returning the reference.
Charge ordinary call and operand evaluation, object use and byte output separately.
Authorization, storage and proof work have independent host limits.
A denied service call cannot change a grant, expose a referent or publish an effect.

## Durable binding

Use one immutable binding row per name as the explicit strong root.
Bind the profile, owner, history, name, original publication head and typed reference.
Keep logical locators private. Check the fixed-width fields and their integrity on access.
Use the same verified write boundary and slot-kind/free validation as M4R1.
New selections can name slots allocated in this group.
Check addition against the final candidate heap, including reused property slots.
Recheck capacity, exact name absence, expected head, control, profile and frontier in
the publication transaction before inserting any binding.
Publish the root, proof, heap, Map changes, frontier, consumer data and outbox atomically.
Keep the root and its origin across output disposition and later publications.

Resolve under the exact current head. Perform one exact name seek and one bounded
geometry and kind/free check, without loading the target body.
Fetch the object on demand through ordinary guest access.
An absent row for a confirmed origin, wrong origin, invalid locator or malformed selected
record fails the operation. Refuse unissued handles without conveying guest authority.
No binding or root enumeration on ordinary open, attachment, lookup or reset.
Count outstanding roots in checked control state and verify the full inventory offline.

Keep collection, logical relocation and instance reuse disabled during this trial.
The pin-only fixture must demonstrate the durable root via independent inspection.
Survival without collection cannot establish tracing correctness.
The subsequent exact collector must include each binding as a strong edge and demonstrate
the difference when it is omitted.

## Proof and replay

Bind the full typed request in input order, including the plain tag.
Journal the accepted private identity on both selection and resolution.
Replay under the same grant and logical limits without consulting a new owner decision.
Require the same completion, raw receipt, output and typed identity.
A lookalike with the same marker cannot satisfy replay.

The owner can have one outstanding publication attempt.
Before submission provide a bounded, immutable attempt description that the owner can
retain or reconstruct from its existing recoverable input source.
Bind the profile, scope, expected head, original frontier, fresh attempt ID, ordered
request commitment, input count, selected names and consumer cursor commitment.
The engine does not manage the owner's journal.
Preserve existing occurrence identities and proof retention.
Use separate versioned domains for requests, accepted outcomes including raw receipts,
ordered typed deltas and the final transition.
The transition proof binds the request, outcome and delta commitments, exact output,
both heads, frontier relationship and consumer data.
Check that the durable proof is internally consistent and matches the request after loss
of the VM journal, including for zero-output publication.
Keep the bounded latest selection witness separate from the outbox.
Verify the selected bindings against that witness before confirmation.
A later resolved publication may replace the witness.
Each historical binding retains its own origin.

Resolve a known ambiguous submission before any guest execution, effect dispatch,
further publication, handle use or disposition.
After process loss recover the owner's outstanding intent under exclusive ownership.
Compare the control, proof, selected outbox and binding rows in one coherent view.
A matching ID alone does not prove commitment.
An unchanged head excludes the submission only after settlement and absence of attempted
new bindings. Otherwise keep the outcome unresolved.
A settled committed result yields the original scoped handles and occurrences without
running the guest again.
The recovery decision determines whether a separately saved expected outcome must
also match the authoritative proof.
Neither option requires a historical receipt database.

## Additional controls before admission

Use the existing standalone delivery envelope under a separate trusted profile selection.
The exact emit and pin rows must be present with the expected owners and service identities.
Keep the single emit row requirement for earlier readers.
Refuse missing, duplicated, substituted or unexpected services, including on generic
restore and portable export.
A serialized service name alone cannot opt the VM into the new mode.
Supply the expected profile and emit tag from the verified store attachment.
Require the standalone envelope with exactly two host rows in increasing owner order.
All other shared-machine fields must be empty apart from the standalone sentinels.

| Field | Output | Handle |
| --- | --- | --- |
| Service | `ironhorse.native-delivery.emit.v1` | `ironhorse.native-delivery.pin.v1` |
| ABI | Catalog emit tag | 1 |
| Name | `emit` | `pin` |
| Declared length | 1 | 1 |
| Captures | Empty | Empty |

Each sealed own global data property must point to its distinct live callable owner.
Check names, descriptors, owners and absence of conflicting callable and iterator brands.
Swapping owners or replacing the canonical data property with an accessor must fail.
A legitimate guest alias, bound function or Proxy needs no additional service row.
Only an invocation of the actual service uses the active grant.
Construction attempts follow the ordinary non-constructor TypeError path.
A caught construction error cannot satisfy the required call.

Exercise a new object in a reused property slot as well as an appended instance.
Verify the maximum group count and lifetime boundary with one-over attempts.
Refuse a reused name before executing the entry and verify a failed input frees its
uncommitted reservation. Check the exact and one-short debit around the service call.
Inject a torn binding, missing row, changed reference, stale proof and lost reply.
Run a fresh process on either side of commit, with and without an output record.
Repeat handle use after two further publications and output disposition.
Use the [wake observer](native-wake-startup.md) and [point budgets](native-map-vectors.md).
Freeze separate proof, root, selected-body and physical transfer ceilings before any
measured run. Preserve the two existing index ceilings for pin lookup.
Count every grant and binding probe, including failed requests, and reserve replay work
for the request, selected identity, lookups and exact comparison.
A bounded logical row count alone cannot qualify physical recovery.

## Guest vectors

Run the paired observer at tag 7 and input 1.
Fresh histories use the same initializer and catalog on both backends.
The consumer supplies the exact role and the handle separately.
Use explicit Uint8Array bytes for all output.
Do not rely on an uncaught JavaScript throw to signal a failed observation.

```js
globalThis.k = { id: 1 };
globalThis.original = { marker: 41 };
globalThis.twin = { marker: 41 };
globalThis.m = new Map([[k, original], [2, twin]]);
```

- Select the value obtained by m.get(k) and emit its marker.
  A later plain entry deletes the row and mutates original through its alias.
  Resolve on a fresh attachment and compare the exact object with original and twin.
  Observe the new marker. Change it once more through the resolved reference.
  Read through original after another reopen.
  Dispose the original output batch and resolve the same binding again.
  Resolve never performs a Map query.
- In a dedicated fixture create and select a fresh object with no guest alias.
  Emit nothing. Close immediately after publication and read its marker through a
  committed resolution. This tests pin-only restart. Exact collection needs a separate
  liveness witness.
- Stage A replacing the value at k, then select it, advance an entries iterator
  and emit 41. B deletes and reinserts the key, advances the iterator, selects a
  different object and emits 42. Use a long nested job for the suffix.
  Probe funded and abort. Repeat, failing B one whole unit short.
  Commit the accepted A alone and retry B at its exact allowance.
  Observe both committed bindings, held pairs, occurrence order and frontier.
  Repeat with B retried in the same group. Compare each to its own funded history.
- Select and resolve from promise jobs after the top-level entry returns.
  A captured service called from a later plain entry cannot access a referent.
  Exercise a throwing conversion hook and a Proxy without triggering either.
- Cover missing, mismatched and double calls even when caught by a guest handler.
  Refusal rolls back the attempted input including provisional output and guest writes.
  An earlier accepted prefix can still publish. Distinguish a successful selection
  followed by an ordinary top-level throw that drains its jobs.
