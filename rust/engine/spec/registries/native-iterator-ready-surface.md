---
id: native-iterator-ready-surface
kind: registry
target: rust
depends: [native-array-item-attributes, native-delivery-accounting]
affects: [IH-ARR-SOURCE-1, IH-DLV-WORK-1, IH-ACC-RECEIPT-1, IH-DLV-ROLLBACK-1]
---

# Recognizing already prepared iterator intrinsics

The [native work measurements](../../targets/native/evidence/m3/installer-work/README.md)
found 822 roster entries considered when a locked delivery interned ordinary JSON names.
The installer created no property in those cases.
The [guest control](../../targets/native/evidence/m3/installer-semantics/README.md)
establishes a separate case where acquisition must install a different pending property
even though the iterator's own `next` is ready.
The [private replay control](../../targets/native/evidence/m3/installer-replay/README.md)
establishes the persisted name floor reached by each path.

The [locked boot and cold resume audit](../../targets/native/evidence/m3/installer-semantics/eager/README.md)
found every effective spelling at or below the floor in one native standalone history.
The same lookup caches and global binding history were ready on both sides of publication.

## Observable behavior

At the Array readiness check and the acquired-iterator check in TypedArray construction,
an implementation may advance the installation floor directly when it proves that the
full incremental pass has no other outstanding work visible to the machine.
Keep the floor unchanged on paths that never enter the installer.
Repeated and nested construction must observe any intervening guest edits.
Preserve property descriptors and key order, name IDs and future allocation order,
environment binding history, subsequent guest output and the persisted floor.
A later input must still observe a completed installation after restart or private replay.

Proof must cover each dependency, implicit name and cached ID that a pass could
materialize, every applicable method, data, accessor and symbol roster, special
constructor and error guards, and current-environment global discovery and repair.
The relevant set follows the enabled engine and environment.
An ordinary new spelling cannot match a previously interned spelling in a positional
table. Imported duplicate spellings, overlapping ID ranges, partial boot and unrecorded
environment history need their own evidence before taking a shortcut.
Being locked down or having a ready `next` does not establish these preconditions.

An implementation may derive transient evidence at boot or restore.
Bind it to the active name table, rosters, environment and ID caches.
Check its validity after any intervening guest getter or iterator method.
Preserve the effects of repairing cached IDs for `prototype`, `value`, `done`,
`length` and `then`.
Preserve per-environment catch-up state or demonstrate equivalent work through a
following computed-key or reflection operation in the same delivery.
Invalidate or rederive it when any relied-on condition can cease to hold, including
replacement of the whole name table.
An edit to a method below the floor must retain the engine's create-only behavior.
A prior global deletion retains its binding history.
A transient materialization hint alone cannot establish completeness.
For any unproved state use the existing ordered installer, including its retry and
partial-expansion behavior.
Beyond this constructor, calls to static TypedArray methods, property reflection, host
relink and other installer users keep their established effects and receipts.

## Qualification

- Compare the locked boot and a cold attachment of its published successor.
  Account separately for work to establish or reconstruct the proof and for work per
  delivery. Vary unrelated names, retained functions and heap history independently.
  If admission moves a roster walk earlier, count it there, including private replay.
  Count preparation on temporary reference machines used to validate an attachment.
  A reference machine that cannot use the standalone shortcut should perform zero
  vocabulary and binding-history probes for it.
- Use the same 0, 1, 32 and 128 name cases across source miss, acquired iterator and
  intrinsic Array paths. Compare funded, exact and one-short budgets on memory and
  SQLite, including a failed successor, private reconstruction and cold reopen.
  Record floor, table size, global history, new names, property placement, output,
  raw and gross fuel, interruption polls, and actual roster and suffix visits.
  Inject interruption at a selected logical check and record where execution stops.
- Exercise a restored partial surface, an unlocked machine with a pending relevant
  method, an accepted duplicate spelling, and exhaustion during dependency creation.
  Compare the original later guest read, property identities and allocation order.
  Include nested calls and deliberate guest deletion or replacement where supported.
  Exercise slot or chunk refusal partway through a genuinely needed installation, then
  retry with sufficient capacity. Compare rollback and the final installation order.
- Remove the proof check in a disposable control and require the observable guest or
  state witness to distinguish the resulting skip. Remove only the shortcut in another
  control and require the physical work counters to detect the restored roster walk.

Reducing physical work can retain the current catalog when every observable charge,
interruption point, result, allocation and recovery decision is preserved.
New guest charges or polling boundaries require a distinct schedule identity.
The native adapter also fingerprints VM source to bind each store history to its reader.
Build fresh paired histories, test cross-profile refusal and retain the historical reader.
Equal fuel on the fixtures alone cannot qualify a migration or cross-version resume.
A common fast path still leaves the price and interruption bounds of the fallback open.

## Computed property keys

The [native computed-key baseline](../../targets/native/evidence/m3/computed-key-install/README.md)
finds a second caller with pending ordinary names during locked execution.
The non-index string arm of `resolve_at_key` invokes the ordered installer on an ordinary
computed property read or write. The static-key control does no installer work during that
guest operation.
At this call site a valid proof may advance the floor under the same completeness and
invalidation conditions as the iterator caller. An unproved state needs the ordered visit
before the key reaches subsequent property operations.
The unlocked pending-method control distinguishes these paths by the emitted byte.

Compare static reads, computed reads and computed writes after 0, 1 and 128 fresh names.
Run on a fresh locked machine, after cold reopen, and during private replay of a staged
prefix after a refusal. Exercise both memory and SQLite.
Require identical output, floor, name and binding order, raw and gross fuel, exact and
one-short boundaries, and subsequent access to the affected property.
Count calls, roster entries, installed properties and polling separately for restore,
pre-execution relink, execution and replay.
On a proved locked state with pending ordinary names require zero execution-time roster
visits at the selected site. Use an unlocked pending relevant name and accepted restored
duplicate-name or incomplete-floor layouts as controls for necessary work.
Other computed-key helpers, reflection and Promise operations have their own call sites.
