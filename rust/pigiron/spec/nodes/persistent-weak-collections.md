---
id: persistent-weak-collections
kind: behaviour
target: rust
world: open
prefix: WEAK
depends: [proxy-guest-family, numeric-global-native66, ephemeron-mark]
sources: [upstream:ecma262-weakmap, upstream:ecma262-weakset, upstream:ecma262-weak-key, upstream:ecma262-weak-map-entries, upstream:ecma262-weak-key-registry, upstream:ecma262-weak-liveness]
---

# Persistent WeakMap and WeakSet

## Contract

The guest surface adds the shared locked constructors `WeakMap` and `WeakSet`
and their prototype methods. It is reachable by untrusted Script. The native
entry points are the existing guest Call and Construct, store point access,
delivery, and consumer-authorized heap reclamation boundaries. This integration
adds no separately callable Rust API. Use the existing [language](language.md),
[heap](heap.md), [store](store.md), [turn](turn.md), [meter](meter.md),
[realm](realm.md), [cold point](vat-wake.md) and [maintenance](heap-reclamation.md)
contracts. The [private native profile 67](weak-native67.md) specifies the base tuple and
point layout.
The release also requires [FinalizationRegistry](finalization-registry.md) under its own
admission and cleanup contract.
Executing the successor supplies no authority to run destructive maintenance. A
backend may defer that operation until its exact tuple and layout qualify.

The [ephemeron marking unit](ephemeron-mark.md) computes reachability for a verified
immutable source.
The store adapter must prove projection completeness, account for actual physical work
and authorize sweep before it may remove committed data.

## Requirements

- **WEAK-SURFACE-1** — Install canonical shared constructors and prototypes
  with the ordinary intrinsic Function/Object prototype links and no collection
  brand on either constructor prototype. Both constructors have length 0 and
  their own nonwritable, nonenumerable, nonconfigurable `prototype`. The
  prototype has its constructor link and String-valued `@@toStringTag` of
  `"WeakMap"` or `"WeakSet"`. The method names are `delete`, `get`, `has`,
  `set` for WeakMap and `add`, `delete`, `has` for WeakSet, with length 1
  except `set` with length 2. Methods are callable and nonconstructible.
  Apply the existing locked manifest descriptor, own-key order and protection
  rules. Expose no collection enumeration, size, clear, species or post-ES2025
  methods.
  WeakRef remains excluded from guest authority.
- **WEAK-CONSTRUCT-1** — Calls with absent NewTarget throw TypeError before
  reading the supplied iterable. Construction reads the effective NewTarget's
  prototype once before allocating the empty branded ordinary object. A
  nonobject prototype falls back to the corresponding intrinsic prototype of
  the NewTarget realm, under the existing bound and proxy constructor rules.
  A missing, undefined or null iterable returns the object before any adder Get.
  Otherwise Get its `set` or `add` once and check callability before obtaining a
  synchronous iterator. Call the captured adder with the new object as receiver
  and ignore its result. WeakSet passes each yielded value. WeakMap requires
  each yielded value to be an Object, reads its `"0"` then `"1"` by ordinary
  guest Get, and passes both. A primitive WeakMap entry throws TypeError.
  A step, done-property or value-property failure propagates directly. A
  malformed WeakMap entry, abrupt entry-property Get or abrupt adder Call
  closes the acquired iterator with the original throw completion under the
  existing IteratorClose rules. Normal exhaustion returns the new object.
  Partial guest effects survive a caught throw according to ordinary execution.
- **WEAK-KEY-1** — Check the matching receiver slot before key eligibility.
  A forged receiver, wrong collection, or Proxy around a genuine receiver
  fails with TypeError without dispatching a Proxy trap. A genuine wrapper
  retains its brand through ordinary prototype changes and hardening. Accept
  all Object values as keys, including callable, boxed and revoked Proxy
  objects, using their own identity. Accept fresh Symbols, with either form
  of description, and every admitted well-known Symbol primitive. Reject
  Symbol.for identities and all other primitives, including omitted keys.
  Key equality is SameValue over accepted identities. Perform no guest
  conversion, unboxing, property Get, proxy unwrapping or registry creation.
  Dynamic symbol eligibility uses at most the selected fixed metadata point
  and performs no description or registration-spelling read or registry scan.
  Canonicalize any equivalent encodings of the same intrinsic object identity
  to a single point key. A malformed selected identity is a store validation
  failure through the existing store channel.
- **WEAK-POINT-1** — For a valid receiver and inadmissible key, `set` and
  `add` throw TypeError, `get` returns undefined, and `has` and `delete` return
  false, with no membership lookup. On an admissible key, `set` inserts or
  replaces the selected value, defaulting to undefined, and `add` inserts
  membership idempotently. Both return the exact receiver. `has` returns a
  Boolean, `get` returns the selected value or undefined on miss, and `delete`
  removes the selected entry and returns its prior membership. A map entry
  holding undefined remains present. Internal entries stay mutable on a frozen
  wrapper, and native harden follows ordinary wrapper properties and prototype
  without inspecting membership or values.
- **WEAK-BOUNDS-1** — Qualify guest point operations from open through commit
  under the existing cold point and dirty-byte budgets. Resolve the receiver
  with a bounded brand probe and access one canonical membership address.
  WeakMap get on hit may additionally access its one selected value address.
  Has, misses and deletions read no value payload; a deletion may erase the
  selected value address. Set writes at most membership and value for its
  selected pair. Add writes at most selected membership. Duplicate add, miss
  delete and read-only probes stage no collection writes. Membership header
  framing has a fixed bound. Map membership frames its selected Value width. Payload work scales with the selected canonical
  Value only, without resolving object bodies or tracing the graph. Require
  zero unrelated key bodies, entry payloads, order records or collector
  accesses. The physical point index may seek logarithmically. Decode and
  logical accesses for equal-size operands are independent of live entries,
  dead entries, historical writes, graph size and maintenance progress.
- **WEAK-METER-1** — Apply inherited dispatch, allocation, prototype,
  property, iterator and guest Call charges once per logical step. Add one
  credit before native call-versus-construct validation and one before wrapper
  allocation after prototype selection. Add one before adder Get, iterator
  acquisition, each step attempt including done, each WeakMap entry Get,
  and each adder dispatch. Add one before receiver validation and, after a
  successful brand check, one before key qualification. For dynamic symbols
  add one before the fixed metadata probe. For admissible keys debit two
  before a read-only membership probe and four before a mutation probe,
  regardless of hit. On a get hit debit one before selected value framing.
  For get and set debit one per started 128 bytes of the selected canonical
  encoded Value before its payload is processed, including undefined. Size
  discovery on read uses bounded framing within the selected point and cannot
  require reading the payload first. Set debits its payload before staging
  either edit. Charge once across suspension for the same logical action.
  Cache, seek depth, history and maintenance do not affect guest credits.
- **WEAK-STATE-1** — Use atomic scoped membership and value edits in the
  active delivery overlay. Reads see staged replacements, additions and
  tombstones. Store all new identities needed by staged records, including a
  newly allocated weak key or conditional value and its new owned references,
  before exposing the checkpoint. The bounded dirty traversal performs no
  global liveness decision, and publication of a referenced record does not
  make it a root. Use the existing rollback for deterministic fuel or quota
  failure and the existing group invalidation for operational I/O or rollback
  failure. Preserve earlier sealed deliveries on successful delivery rollback.
  Reopen, and transfer where admitted, preserve collection, key and value identities,
  entry state and persisted bound methods through the exact compatible tuple.
  Lost acknowledgements reconcile by the existing marker protocol.
- **WEAK-LIVE-1** — For one verified source, including earlier sealed deliveries
  for a logical GC input, begin with its complete
  root inventory and close over strong edges, including ordinary wrapper
  properties, prototypes, execution references and any independently reachable
  type companions. Then take the least fixed point of adding a WeakMap
  entry's value and its strong closure whenever both the owner and key are live.
  WeakSet entries add no edges. Ordinary durable object and fresh symbol keys
  require a live witness. Canonical intrinsic objects and well-known Symbol
  tokens available through the exact manifest remain live independent of a
  stored pointer to those identities. Registered Symbols retain their existing
  registry roots and cannot be weak keys. A value does not establish a key's
  liveness solely through the entry being considered. Preserve a membership and
  its required points in the live graph iff both owner and key are live at
  logical collection. A value independently live gives no protection to a dead-key
  entry. An authorized new reference comes only from existing authority, never
  a guessed ID, a weak row, an old proof or a retired pin.
- **WEAK-COLLECT-1** — Qualify incremental closure and removal separately from
  execution. Bind private work to the same exact source snapshot, classifier
  policy and scratch identity. Complete and validate an unbroken role census
  before treating unmarked identities as dead. Process one indexed successor
  or bounded point operation at a time. A qualifying worklist can index each
  validated ephemeron by both owner and key, enqueue each newly marked identity
  once, and activate a row when the second endpoint is marked. A WeakMap value
  may itself be an owner or a key. Include membership, companion, reverse
  indexes, pending work and cursor edits in both maintenance budgets. No
  activation may hide a full fanout scan. Check sufficient advancing allowances
  for each phase. Unknown or malformed records and incomplete proof cannot
  authorize deletion. After a source change, rebuild or revalidate the proof
  against the new source before any destructive step under
  [GCQUERY-AUTHORITY-1](gc-store-queries.md#requirements).
  In a profile with replayable logical GC, only that input
  performs GC invalidations, together with target and token clearing.
  Between inputs apply [RECLAIM-RETAIN-1](heap-reclamation.md#requirements),
  including entries observable by pending callbacks. Ordinary guest changes
  retain their usual semantics. Where a weak-only tuple separately admits
  maintenance removal, require proof that the affected entries are unobservable.
  Remove only discharged rows, proved dead endpoints and exclusively dead
  companions, with a publication plan that preserves checkpoint and
  transfer validation at each visible head. Use the consumer's exclusive,
  expected-head boundary and unique marker. Maintenance advances no guest
  frontier, changes no delivery budget, and executes no guest code or hooks.
  Preserve existing output batches and identities and create no output.
  Ordinary wake, transfer and delivery require no maintenance work.
- **WEAK-COMPAT-1** — Admit only a fresh explicitly selected successor tuple
  with recorded format, profile/mask, manifest, schedule and type/point codecs.
  Reject cross-tuple grants and images containing unadmitted weak brands,
  intrinsic references or reserved rows, including isolated companions on
  import. Validate exact owner kind, canonical key and admissible identity,
  live Value representation and both membership/companion directions when
  doing full validation. Selected operations apply their local checks and
  retain the foreground point bounds; a membership-only operation need not
  check an untouched payload. Previous tuples keep their execution, import and
  fuel contracts. Opening an old checkpoint does not migrate it. Release
  qualification covers native and browser execution for each supported profile
  and explicit unsupported maintenance outcomes for unqualified layouts.

## Vectors

Each Script probe starts with a fresh realm. Letters in the graph rows denote
distinct durable identities. `A:k→v` is an entry of WeakMap A. A `→` outside
an entry is a strong edge. Graph outputs list newly relevant identities only.

| ID | Probe | Expected |
| --- | --- | --- |
| G1 | Method lengths in WeakMap order delete/get/has/set, then WeakSet add/delete/has. Check prototype brand and call without new on an iterable with a throwing iterator getter. | `1,1,1,2,1,1,1`. Unbranded prototype and call without new both throw TypeError. No iterable hook. |
| G2 | Construct WeakMap through a custom NewTarget. Instrument its inherited set getter, iterator acquisition, entry Gets 0 and 1, captured Call throwing sentinel T, and the iterator return getter throwing U. | `adder,iterator,0,1,call,return`, then exact T. |
| G3 | WeakMap constructor whose iterator result has a throwing value getter. WeakSet constructor with a captured adder that throws T and return method logging close. | Exact value sentinel and no close for the first. Exact T and one close for the second. |
| G4 | Try fresh absent-description and equal-description symbols, Symbol.iterator, Symbol.for("x"), object key and its revoked proxy. Borrow a WeakMap method on a Proxy receiver using a recorded trap. | Fresh identities distinct. Well-known, object and revoked proxy keys accepted. Registered key insertion fails and reads miss. Proxy receiver throws with zero traps. |
| G5 | Freeze the wrappers, store undefined and add membership, then delete twice from each. | Mutators return their receivers. Map hit is undefined with true has. Delete results true then false for both. |
| P1 | Fresh SQLite processes, equal operation scripts with 1,024 and 1,000,000 entries. Test hit, miss, replacement, first insertion and deletion at both scales, including ordinary and fresh symbol keys. | At most one membership and one permitted selected get value read. Zero unrelated bodies, order records and collector work. Equal credits and logical counts for equivalent probes. Native cold page and byte limits hold. |
| F1 | Additional work after inherited entry for an ordinary object-key WeakMap get hit with one-byte undefined payload, a get miss, a registered-symbol has, and an ordinary object-key set of undefined. | `6,4,3,7`. One-short fails before its unfunded step and leaves no staged edit. |
| D1 | Seal an insertion in a group, mutate its value and exhaust fuel in a later delivery, read again before retry, retry with exact fuel, publish, lose acknowledgment then reopen. Repeat with an operational staging failure. | Sealed original value survives deterministic rollback. Retry publishes one replacement and one output batch. Operational failure invalidates the unpublished group. |
| L1 | Roots `A,k,B,S`. Entries `B:j→x`, `A:k→j`, `A:d→w`; `w→d`. WeakSet S contains j and d. | `A,k,B,S,j,x` live. Keep first, second and S:j rows. Remove A:d and S:d; d and w die. |
| L2 | Roots `A,k,v`. Entries `B:k→x`, `A:d→v`, `A:i→y` where i is manifest well-known. | `A,k,v,i,y` live. Keep A:i only. B, d and x die. |
| C1 | Pause before removal, publish a new pin to newly allocated key d and stage an entry A:d→v in the same authorized publication, resume old proof, then take new slices. Fault publication before and after commit and transfer each exposed head. | Old proof cannot remove anything at the new head. Fresh proof retains d and v when A stays live. Exposed heads validate, replay agrees and existing output IDs remain exact. |
| X1 | Transfer wrong-tuple images and images with orphan value, missing value, registered-symbol key, wrong owner brand, or alternate encoding of an intrinsic key. Wake genuine earlier checkpoints. | Import fails each malformed image. Earlier checkpoints wake without scans, migration or new fuel. |

G1–G5 cover WEAK-SURFACE-1, WEAK-CONSTRUCT-1, WEAK-KEY-1 and WEAK-POINT-1.
P1 covers WEAK-BOUNDS-1. F1 covers WEAK-METER-1. D1 covers WEAK-STATE-1.
L1 and L2 cover WEAK-LIVE-1 at logical clearing.
C1 covers WEAK-COLLECT-1 on a tuple admitting those operations.
X1 covers WEAK-COMPAT-1. Native and browser qualification adds the pinned
WeakMap and WeakSet Test262 constructor and prototype shards plus stratified
strict Script class, proxy, compartment and restart probes. Use reviewed
per-case target dispositions for host harness dependencies such as a foreign
realm, and exclude no supported guest case by directory prefix.

## Decisions

- The [realm capability policy](../decisions/realm-capabilities.md) governs guest reachability and the exclusions (WEAK-SURFACE-1).
- The [native maintenance decision](../decisions/native-reclamation-boundary.md) governs the safe point (WEAK-COLLECT-1).
- Weak storage and work records the proposed point split and work charges
  (WEAK-BOUNDS-1, WEAK-METER-1, WEAK-STATE-1, WEAK-COMPAT-1).

## Open questions

- Browser and transfer admission remain open in weak-native67-release.
  Stable tariff adoption remains open in weak-storage-work (WEAK-METER-1,
  WEAK-STATE-1, WEAK-COMPAT-1).
- Qualify complete reclamation coverage and bounded installation of cross-linked
  dead points before enabling destructive maintenance (WEAK-COLLECT-1).
