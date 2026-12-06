# Which engine should we build on?

**The [four native trials](../engine-trials/README.md) changed my recommendation to IronHorse
for the next engineering investment.**
The analysis below records the original hypothesis and the tests proposed to challenge it.

**Keep PigIron as the lead candidate for a persistent vat engine.
Give IronHorse the first opportunity to displace it.**
This is a recommendation as of December 6, 2026.
Development remains paused.
The [comparison](COMPARISON.md#revisions-and-evidence) pins the sources, measurements and
limitations behind this assessment.
The trials below are proposals.

For a team shipping the broadest working native JavaScript engine soon, I would pick IronHorse.
It has the stronger language implementation, a working reclaiming collector, real embedding
experience and more ways to detect semantic regressions.
For the [engine we set out to build](spec/decisions/project-charter.md), I give more weight to
whether a small delivery can stay small as durable state grows.
That property depends on how objects are named, reached, mutated, traced and committed.
PigIron already uses persistent identities for those operations.
IronHorse has real mechanisms for lazy access, but some important operations bypass them.

**The decision turns on which advantage is cheaper to reproduce.**
Can IronHorse keep its JavaScript implementation while making ordinary work proportional to
what the guest touches?
Can PigIron keep selective access while reclaiming garbage and completing strict JavaScript
at a sustainable cost?
A successful IronHorse storage experiment would change my recommendation sooner than another
round of PigIron built-in additions.

## What survives the trip to a complete engine?

### The unit of persistence

Follow one operation from a cold start through durable publication.
The guest retrieves a value from a large Map, reads a marker and emits it.

* **IronHorse** can fetch slot pages and chunk extents on demand.
  Opening still reads the free list and restores native tables, including collections.
  The first lookup indexes the pending entries in the restored collection.
  A lookup can therefore touch every entry even if the VM never follows most references
  to their value objects.
  Checkpointing can skip an unchanged collection section.
  Changing one entry can bring the whole section back into the write path.
  See [store open](../engine/ironhorse-snapshot/src/store.rs),
  [restore](../engine/ironhorse-snapshot/src/machine.rs),
  [index construction](../engine/ironhorse-vm/src/bulk.rs) and
  [section extraction](../engine/ironhorse-snapshot/src/snapshot_roster.rs).
* **PigIron** seeks by Map identity and canonical key, then by value identity.
  It maintains insertion order separately.
  That design charges inserts for multiple records and leaves obsolete rows behind when
  `clear()` advances the collection epoch.
  It also means a tiny operation pays for record access at several layers.
  See [index maintenance](src/heap/indexed_map.rs) and the
  [cold lookup fixture](tests/support/README.md#cold-bound-map-lookup-in-native-profile-47).

The profile 47 SQLite middle-key hit read one value body and 7,143 logical bytes at both
1,024 and one million object keys.
Grouping the [recorded run](ROADMAP.md#workflow-repair) by namespace and key exposes the
fixed cost of the operation.
To reproduce, count field five of the `engine … read` lines per child in the
[Map witness](targets/native/cold-map.json) output.
Each size had **134 reads across 46 distinct addresses**, with 50 reads to two addresses.
Repeated visits can observe different state and do not imply 134 disk reads.
This result supports selective access and also gives a concrete reason to measure fixed
overhead on warm, computation-heavy workloads.
The physical pager measurements came from a separate run.
The full [wake contract](spec/nodes/vat-wake.md) includes other keys, misses and exports.

IronHorse could keep slot identities and its guest Map methods while storing entries and order
independently.
The question is whether that change stays local when the collector needs to see nonresident
edges, an iterator survives mutation, or a checkpoint changes one value.
Also measure arena-sized metadata, dirty bitmap scans and slot-page decoding.
A fast indexed query alone would leave those costs unresolved.

### Long-lived state and deterministic GC

IronHorse has the stronger collector today.
Its [exact collector](../engine/RECLAMATION.md) traces weak dependencies, frees slots and
compacts chunks.
It can make a lazy heap resident and cause a near-full checkpoint.
The partial collector cannot reclaim chunks or establish exact weak liveness.
The generational path can make different choices after reopen.
The existing exact collector is valuable as an oracle for a more incremental implementation.

PigIron has the more serious immediate viability risk.
Its [history fixture](spec/registries/native-workload-history.md) found all 16 discarded cycles
and all 16 captured properties after every await had settled in that arm.
Profile 69 identifies dead targets and stages finalization, but still retains ordinary garbage.
Worse, it charges for traversing dead rows.
Deleting them could turn a later out-of-fuel GC into a success.
That difference alone would make optional maintenance visible to the guest.

The [accounting decision](spec/decisions/reclamation-gc-accounting.md) requires a successor
that charges for tracking allocations and edits as they occur, then bills remaining logical
work at GC.
This touches writers, rollback, the meter and both stores.
The [first native candidate](spec/registries/native-reclamation-profile-61.md) can walk
inventory, but still needs a proof that arbitrary linked garbage can be deleted safely.
It also predates [weak retention and finalization](spec/holes/weak-reclamation-certification.md).
A strong-only sweep would retire one risk and leave the hardest integration question open.

For both engines, allow exclusive maintenance to finish before another input.
Keep finalizer delivery under separate consumer control.
The important distinction is between guest-visible liveness decisions and when the store
recovers space.
Test those independently, including after an interruption.

### What a restart promises

IronHorse already [carries suspended awaits](../engine/ironhorse-snapshot/tests/async_carry.rs)
and [locked state](../engine/ironhorse-snapshot/tests/lockdown_carry.rs).
Its checkpoint writer checks the predecessor.
Two gaps illustrate the distance from that foundation to the desired contract.

1. A live guest-created Compartment currently prevents a checkpoint.
   Its environment can travel, but the instance binding and lifetime relationship need
   [additional representation](../engine/ironhorse-vm/src/interp/persist.rs).
   This looks like a contained extension worth testing with a retained cross-compartment closure.
2. With grouped checkpoints, a halt can discard earlier unpublished successes in the
   [persistent adapter](../endo/src/ironhorse_engine.rs).
   PigIron's [delivery contract](spec/nodes/turn.md) preserves them and rolls back just the
   failed input.
   IronHorse could first reproduce the outcome by replaying the private successful prefix.
   Measure how retry cost grows with group length before accepting that design.

PigIron's [SQLite path](src/sqlite.rs) can publish the heap, input frontier and ordered
system calls together.
An acknowledgement lost after commit is reconciled against that published history.
The consumer owns external delivery and deduplication.
The [current native profile](ROADMAP.md) still excludes generic consumer invocation,
checkpoint transfer and browser execution.
Separate successes across profiles do not establish one working product.

### Language breadth, extensibility and cost of change

The [Test262 evidence](COMPARISON.md#test262-coverage) favors IronHorse for breadth.
Its historical audit inferred 39,386 passes among 42,115 filtered core files with SES disabled.
PigIron's profile 68 diagnostic passed 17,157 of 19,764 language variants and 7,302 of
17,057 built-in variants in a locked environment.
Different pins, modes, realms and helpers rule out subtracting these percentages.

There is a useful bound inside PigIron's own run.
Even granting passes to all 4,645 built-in harness errors and 282 unimplemented variants,
the 4,828 existing failures leave **12,229 of 17,057, or 71.7%**, with those failures unchanged.
Array and String account for 1,740 failures between them.
Classify these by root cause, including intentional
[realm deviations](spec/registries/intrinsic-release.md).
One missing abstract operation may explain many cases.
Keep the own-method harness diagnostic separate and retain the frozen inherited assignment rule.

One example shows why restart testing needs a separate language oracle.
Create a Map with key `x`, take a keys iterator, clear the Map, insert `y`, then reopen.
IronHorse's [restart test](../engine/ironhorse-snapshot/tests/iterator_carry.rs) expects the
first call to `next()` to report completion, just as it does without a restart.
[ECMAScript 2025][map-clear] preserves the list for live iterators, so this iterator should
yield `y`.
An iterator that already reported completion should stay done.
Use both as controls when changing the persistent index.

[map-clear]: https://tc39.es/ecma262/2025/multipage/keyed-collections.html#sec-map.prototype.clear

Measure the cost of closing three different kinds of gap.

* **A library method** can reuse existing value representations.
  Even here, PigIron's Array search implementation commit `8f1c87d0e` touched 17 files,
  including compiler identification, wire format, manifests, two stores and conformance.
  Most added lines were tests.
  Check whether routine changes can share one development profile between releases.
* **An operation that calls back into JavaScript** can expose incorrect coercion order,
  getters, proxies, exceptions and iterator closing.
  Fixing a common abstract operation has much more leverage than adding method names.
  Test reentry, budget exhaustion and rollback along the same path.
* **New durable state** multiplies the obligations.
  For example, a resizable buffer with several live views needs correct aliases, resizing
  during callbacks, persisted view bounds, metering, tracing and restoration.
  Review how many independently maintained representations must change in each engine.

Both engines separate compilation from execution.
IronHorse has more reusable compiler and runtime machinery, including dynamic compilation.
Its [module model](../engine/ironhorse-vm/src/module.rs) goes further than its
[compiled module execution path](../engine/ironhorse-vm/src/interp/dispatch.rs).
Named dependencies and top-level await still need work there.
PigIron's [verified artifacts](spec/nodes/aot.md) bind persisted callables and suspension
points to code, with [registry work](spec/holes/wire-registries.md) still open.
Adding modules later would require linking, live bindings, cycles and durable jobs.
An early requirement for general module execution or runtime compilation strengthens
IronHorse's case.

PigIron's [compiler](src/compiler.rs) currently caps a Script at 65,536 UTF-8 bytes and its
[VM](src/vm.rs) limits call depth to 64.
Try actual application bundles before estimating compatibility from small tests.
The 69 cumulative Script artifact identities are historical development steps.
Define which releases must reopen old stores, how to migrate the rest and which single
configuration must pass every gate.
IronHorse also needs an explicit
[upgrade policy](../engine/ARCHITECTURE.md#release-and-compatibility-identifiers).
Neither line counts nor the existence of a spec graph answer how much change will cost.

### Native and browser operation

Both core VMs forbid unsafe Rust.
IronHorse has real [browser execution evidence](../engine/WASM-BLOCKERS.md) and
[stack checks](../engine/stack-lanes/README.md).
Its [workerd experiment](../engine/wasm-worker-spike/README.md) uses a different store and
unsafe Rust in its experimental bridge.
A safe browser adapter with durable publication remains separate work.
PigIron has [Chromium and IndexedDB evidence](README.md#cold-browser-wake) for a suspended
await with a million unrelated records, using a [JSPI bridge](browser/vm-worker.mjs).
Its Wasm decoder excludes profiles 63 through 69.
Qualify native Rust first, then require the same language and recovery semantics on the
intended browser targets.

## How to decide without funding two complete engines

Use the [common measurement protocol](COMPARISON.md#a-common-benchmark-and-conformance-protocol).
Start with the smallest experiments that could reverse the choice.
Stop a candidate when further progress would require replacing the very subsystem that
justified choosing it, and reassess that cost explicitly.

1. **Test the IronHorse storage boundary first.**
   Run the existing lazy path before changing it.
   Pin sufficient slot and chunk limits for a million objects and report the defaults.
   Compare 1,024 and one million numbered keys, then object identity hits and lookalike misses.
   Measure fresh open through publication and close, one replacement, one insertion and
   ordered iteration.
   If the trace confirms a scan, try independently addressable collection rows.
   Require no unrelated value bodies on a point read, no collection rewrite on a read,
   and no hidden linear scan or re-encoding on a point update.
   Repeat with unrelated ordinary objects to detect a Map-only shortcut.
2. **Test PigIron's ability to reach steady state.**
   Keep live state fixed while creating dead cycles, cleared Maps and discarded buffer pages.
   Retain a live alias, a suspended await, a weak-key chain and an eligible finalizer.
   Require dead inventory to disappear and capacity to become reusable across repeated runs.
   Track write amplification, scratch space, peak residency and maintenance time.
   Interrupt and reopen during maintenance.
   Compare sweep enabled and disabled at exact and one-credit-short logical budgets.
   Check each engine against its own uninterrupted outcomes and charges.
3. **Run the same application and failure trace on both.**
   Stage success A, exhaust B after it mutates state and emits, retry B, then lose the
   acknowledgement after publication.
   Resume the await, run GC, reopen and separately request finalizers.
   Compare identities, ordered outputs, callbacks and the next delivery with the control.
   Use one supported configuration per engine throughout.
   Pair this with one pinned strict Test262 run and representative application bundles.
   Record root causes and the engineering effort to close a sample from each class above.
4. **Price the workload that will actually run.**
   Measure warm execution, wake, publication, collection and recovery separately.
   Include hardening existing 1 MiB and 100 MiB views, then time ingestion and copies separately.
   Report host costs independently.
   For each representative session, multiply event counts by measured mean costs for
   nonoverlapping phases and sum them.
   Measure tail latency on whole sessions directly.
   If one engine saves time per wake but costs more per warm delivery, divide the wake saving
   by the extra warm cost to find how many deliveries erase the benefit.
   Vary publication cadence and GC frequency before making a throughput claim.

**Choose IronHorse** if selective access survives mutation, publication and tracing with
localized changes, and the same build can satisfy staged rollback and restart requirements.
Its broader existing semantics would then be the harder advantage to reproduce.

**Choose PigIron** if IronHorse keeps doing whole-heap work on ordinary deliveries and
PigIron demonstrates reclaimable steady state, replay-invariant charges and a credible
rate of closing the measured application and language gaps.

**Choose neither for release** if both fail those tests.
Keep the shared corpus, workload drivers and failure traces.
Avoid combining one engine's bytecode with the other's heap until there is evidence that
translating closures, exception state, suspended frames and charge points is cheaper than
finishing one coherent engine.
