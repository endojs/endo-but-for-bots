---
id: heap
kind: behaviour
depends: [store, realm, aot]
---

# Persistent heap

## Contract

A checkpoint describes the reachable object graph of a persistent engine, including its realms and
the executable state needed to invoke saved functions on a subsequent delivery.
A delivery observes the committed checkpoint plus the provisional changes staged for publication,
including changes made by earlier deliveries in the same group.
Heap identities are opaque, stable within an engine lineage, and independent of process addresses,
cache locations, and the choice of backing adapter.
With the same committed checkpoint and subsequent inputs, guest code observes the same language
state and behavior whether execution continues in place or resumes in a fresh process.

```ts
export interface HeapIdentity {
  readonly lineage: string;
  readonly kind: 'object' | 'symbol' | 'private-name' | 'environment' | 'realm' | 'code';
  readonly key: string;
}

export interface IntrinsicReference {
  readonly manifestVersion: string;
  readonly scope: string;
  readonly intrinsic: string;
}
```

## Requirements

- **HEAP-IDENTITY-1** — Preserve object identity, aliasing, and cycles between deliveries and across
  restart.
  Persist references as typed identities with a defined scope.
  Preserve fresh symbol identity, the applicable shared registries and well-known symbol
  scopes, and the private-name identities used for private fields, methods, and brands.
  Two unregistered symbols with equal descriptions remain distinct.
  Allocate fresh identities without colliding with any identity still observable by a guest or host.
- **HEAP-RECORDS-1** — Represent every reachable value and object kind admitted by the language
  and realm contracts, including globals, lexical environments, closures, and executable code.
  Preserve prototype links, own property keys and their specified order, complete data and accessor
  descriptors, extensibility, and all observable internal state.
  Preserve internal slots and exotic behaviors under the selected language and realm
  profile. This covers collection order, iteration state, proxy target and handler or
  revocation state, and the internal state of standard native objects such as RegExp.
  Preserve the binding from an authorized syscall endowment to its operation tag.
  Reopening cannot grant a new tag to a retained function or select one by guest input.
  Preserve environment links, binding identity and mutability, and each closure's references to its
  environment, realm, and immutable code artifact.
  Persist compartment admissions as references to their immutable code artifacts, including
  artifacts with no currently reachable closure.
  The format defines canonical scalar and record encodings, including distinctions such as signed
  zero where observable, and validates records before using them.
- **HEAP-INTRINSICS-1** — Give checked references to intrinsic identities through a versioned
  manifest that records the identity scope and the implementation or immutable recipe for each
  intrinsic.
  Resolve each reference to the same identity that a fresh lookup in its intended scope produces.
  A manifest may certify that the intrinsic's descriptors and all observable internal state are
  fixed.
  Represent such intrinsic definitions through the manifest alone, even when a committed heap
  record explicitly references the intrinsic.
  Persist mutable descriptors or internal-slot state as required, even when the wrapper object is
  frozen.
- **HEAP-STARTUP-1** — Initialize a fresh engine's roots, realms, and compatibility metadata in an
  atomic first checkpoint.
  Resume an initialized engine from its committed roots and manifest.
  A failed or interrupted initialization leaves a retryable fresh store or a complete checkpoint.
  Check checkpoint and artifact compatibility metadata before exposing the roots.
  Validate each root before exposing it and each code artifact before its first invocation.
  Resume establishes one checkpoint without traversing the reachable heap or loading all code.
- **HEAP-LAZY-1** — Resolve objects and code on demand from the checkpoint and staged
  delta. Reuse identities throughout execution of the unpublished group.
  Build the write set from dirty existing records and new records discovered by following
  references from those dirty records and from newly installed roots.
  Traverse only new records and deduplicate by identity, including when they form cycles.
  A reference to an already stored identity ends this traversal.
  If that identity is dirty, its record independently contributes its changed references.
  The first format may conservatively write back dirty existing records loaded by the delivery even
  when a root change may have made them unreachable.
  Clean existing records stay out of the write set.
  Starting a delivery, reopening, and publishing its checkpoint require no full heap scan.
  Rolling back a delivery undoes its changes and allocations and preserves the overlay at its
  entry. Aborting the group discards the entire overlay.
  Speculative identities never escape the unpublished checkpoint as usable host handles.
- **HEAP-ROOTS-1** — Retain every entity reachable from committed realm roots, explicit host
  pins, and retained execution references through object, symbol, private-name, environment,
  realm, or code edges. WeakSet membership and WeakMap keys are weak edges.
  A reachable WeakMap retains an entry's value when its key is reachable independently of
  that entry. Apply this ephemeron rule transitively, since a value retained by one entry
  may make another entry's key reachable. A weak key does not keep itself alive through
  its own value.
  Preserve all observable membership and values across restart. Physical collection,
  cache eviction and reopening cannot change guest behavior or deterministic fuel.
  The profile exposes no WeakRef.
  [FinalizationRegistry](finalization-registry.md) defines the pending release obligations
  for registration edges, durable cleanup state, and the boundary at which cleanup can
  affect guest behavior.
  Reopening restores authorized access through those roots and the applicable boundary protocol.
  An internal identity, a guessed key, or a record's presence provides no authority to obtain a
  host handle.
  Unpinning removes that pin's root and ability to retrieve its value through the pin.
  It leaves references obtained independently and all other access paths intact.
  A new pin gets a fresh token and cannot make an old token valid again.
  The first syscall primitive records bytes and creates no heap roots.
  Compartment admission records reachable from realm roots retain their code references even
  when no closure references the admitted artifact.
  This retention preserves the admission's compartment scope.
  A checkpoint may retain unreachable records without providing access to them.
  Explicitly supported native maintenance follows the
  [bounded reclamation contract](heap-reclamation.md).
- **HEAP-COLLECTION-1** — Represent a persistent native collection with small metadata records
  and independently addressable entry or index records.
  Cold wake, one native `Map` lookup, and publication of an explicit scalar syscall require no read, decode,
  validation, or index reconstruction proportional to the number of entries.
  This guarantee covers opening the committed roots, locating a pinned map, loading the selected
  value, and publishing its output.
  A commit that changes one entry writes only the affected sub-records, index paths, and
  required checkpoint metadata.
  Entry and object reads observe the same snapshot.
  See [Persistent Map](persistent-map.md) for collection semantics and the workload.
- **HEAP-EXECUTION-1** — Checkpoint execution state at a supported safe point without
  observing a partly executed instruction. Persist pending promises, reaction order, and
  suspended async continuation data, including state needed to bind a later consumer input.
  At quiescence there are no runnable jobs. Pending continuations retain their values and
  executable artifacts.
  Persist suspended generators and iterator helpers, including their position,
  captured state, pending completions and exhausted state.
  Restore admitted arrays, buffers and views with their element state, identity and shared
  backing relationships intact. Preserve observable detachment, resize limits, offsets,
  view lengths and length-tracking behavior where specified by the profile.
  Resuming from a committed checkpoint preserves guest observations and accounting for
  subsequent deliveries.

## Vectors

- **HEAP-IDENTITY-1** — Persist a self-cycle and two paths to one object, reopen, mutate through
  either path, and observe the mutation and identity through the other paths.
  Allocate a new object after reopening and compare it with the restored object.
- **HEAP-RECORDS-1** — Persist a realm global referring to an object with a custom prototype,
  ordered own keys, a non-enumerable property, and an accessor backed by a closure.
  Persist two closures sharing a mutable binding and one closure referring to an immutable binding.
  Reopen and compare descriptors, prototype, extensibility, key order, closure behavior, and signed
  zero with their pre-close observations.
  Reopen with a compatible checkpoint manifest and an invalid code record for a saved closure.
  Invoking that closure fails validation before executing the invalid artifact.
- **HEAP-INTRINSICS-1** — Initialize an idle realm and count its logical heap and code rows for
  manifest-certified frozen intrinsic definitions.
  Commit a property explicitly referencing one of those intrinsics and reopen.
  The two row counts remain zero, and the property and a fresh lookup compare as the same identity
  according to the manifest's sharing rules.
  Where the profile exposes an intrinsic with mutable internal slots, verify that freezing the
  wrapper still permits its specified slot changes and that supported changes survive restart.
  An unknown manifest reference yields a compatibility diagnostic before exposure.
- **HEAP-STARTUP-1** — Interrupt initial publication and reopen.
  The store permits retryable initialization or exposes the complete initial state.
  Save a mutation and reopen again.
  The mutation is present, initialization has not run a second time, and an invalid root fails
  before exposure.
  Reopen a checkpoint with an artifact reachable only through a compartment admission, and invoke
  the admitted script in that compartment without readmitting its artifact.
  Repeat with an invalid record for that artifact and otherwise compatible checkpoint metadata.
  Reopening still need not load the artifact, and invocation fails validation before guest execution.
- **HEAP-LAZY-1** — Instrument logical record operations, reopen a large checkpoint, and update
  a small subgraph.
  Attach a new cycle through one dirty existing record, attach a new object through an authorized pin,
  and allocate a temporary object that neither path references.
  The attached records are written once each, the temporary record is absent from the write set,
  and clean existing records are neither fetched for tracing nor rewritten.
  Inspect a closure whose artifact has not loaded, then invoke it.
  Its artifact is validated before any guest instruction from it executes.
  Competing publication allows an old coherent read already in progress or an explicit stale
  result, and never causes one delivery to combine old and new closure records.
  Abort an overlay with new allocations.
  No new record or usable host handle survives.
- **HEAP-ROOTS-1** — Persist a closure whose only path to an object is a captured binding.
  Pin an otherwise unreachable cycle, then reopen and use the
  pin to access the cycle.
  Unpin and reopen again.
  The first format can retain the cycle's rows.
  The old pin and a raw row identity both fail to provide a handle, and the closure still works.
  Repin using an independent authorized reference and verify the prior pin token stays invalid.
  Separately emit a copied byte payload computed from an otherwise unreachable object.
  Reopen and recover the payload without executing the delivery. The syscall does not establish
  an authority path to the original object.
- **HEAP-ROOTS-1** — Keep two WeakMaps and a WeakSet in a root. Keep the first WeakMap's
  key independently reachable. Store the second WeakMap's key as the first entry's value,
  and add the second key to the WeakSet. Reopen, obtain the second key through the first
  map, and verify WeakSet membership and the second map's value. Compare with an
  uninterrupted run. No cleanup job runs in either case.
- **HEAP-COLLECTION-1** — Cold wake a committed vat with a pinned native `Map` containing
  one million entries, each pointing to a different object.
  Look up one fixed-size key, inspect one fixed-size property on the returned object, and
  emit that property through a fixed-size byte syscall.
  Recover the original tag and payload after reopening, without replaying the delivery.
  Instrument the full wake-to-commit path and compare to the same operation on a small map.
  The number and bytes of decoded entries and value-object records stay bounded independent of
  map size. No unrelated value object is loaded.
  Repeat with a write replacing one entry, and observe no traversal or rewrite of other entries.

- **HEAP-EXECUTION-1** — Stage an async function awaiting consumer input. Retain an array
  and two views of one buffer in its suspension state. Publish at quiescence and reopen.
  Complete the pending input and check continuation order, array holes, and whether writes
  via one view are visible via the other with the same buffer identity.
  Compare the queue order, fuel accounting and guest observations to the same delivery
  sequence without reopening.
- **HEAP-IDENTITY-1** — Persist two fresh symbols with the same description and a class
  instance with a private field. Retain aliases to both symbols and the class's field reader.
  After reopening, the aliases remain distinct and read their respective properties, and
  the original reader accepts the instance's original private brand.
- **HEAP-EXECUTION-1** — Pause a generator inside a `try` block, persist it, and reopen.
  Resume with `return` and compare yielded results, `finally` side effects and exhaustion
  with an uninterrupted control.

## Decisions

- [Commit boundary](../decisions/commit-boundary.md)
- [Output retention](../decisions/output-retention.md)
- [Store authority](../decisions/store-authority.md)

## Open questions

- What limits apply to durable pin counts or pin lifetimes?
