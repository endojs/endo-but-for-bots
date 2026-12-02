---
id: fuel-model
kind: decision
status: decided
affects:
  - fuel-balance
  - METER-SCHEDULE-1
  - METER-NATIVE-1
  - METER-HARDEN-1
  - METER-RESOURCE-1
  - METER-BOUNDARY-1
  - METER-HOST-1
---

# Fuel schedule and resource limits

## Decision

The owner requires that an exhausted delivery roll back and be retryable with a fresh
budget. The checked representation, debit order and accounting rules below are engineering
defaults that implement that policy. The [fuel registry](../registries/fuel.md) fixes the
complete schedule for the constant Script slice. Numerical and sizing rules for later
slices are design targets until their admissible operations, charge points and quota
boundaries are fixed in their registries.

- Use checked unsigned 64-bit fuel balances.
  Admit only representable budgets.
  Derive the schedule uniquely from the verified artifact version, goal, and profile tuple.
  Changing charges requires a new execution profile.
  Report the derived schedule identity, admitted budget, and consumed fuel per delivery.
  Charge 1 unit before every verified guest instruction.
  Charge an additional 2 units for native dispatch, then operation-specific work.
  Optimizations preserve the specified charge points and observable exhaustion boundaries.
- Define bulk string copies and comparisons over logical UTF-16 code units, charging
  1 unit per 16 admitted units or partial group before processing the group.
  Charge UTF-16 input in the specified logical order without depending on physical encoding.
  For a traversal, charge 2 units per previously unseen nonterminal object whose body is
  processed, 1 unit per own descriptor inspected, and 1 unit per outgoing reference edge
  incurred by a descriptor.
  Data descriptors have one edge for an object value and zero for a primitive value.
  Accessor descriptors have one edge per present getter or setter, including two edges
  when both references alias.
  Charge 1 unit to inspect the prototype slot, including a null prototype.
  A non-null prototype target has no additional edge debit beyond this unit.
  A revisited target earns no node debit, while every inspection and edge still costs fuel.
  For harden, these debits include the logical reads of the node and its edges and the
  staged update to the node's frozen state.
  Only a manifest-certified transitively immutable intrinsic subgraph may be terminal.
  Certification excludes reachable mutable globals, evaluator state, and mutable slots.
  An incoming edge to a terminal node costs the same as any other incoming edge.
  A shallow-frozen ordinary object still earns the usual traversal debits and its mutable
  children are visited.
  Queue newly discovered ordinary objects in FIFO order.
  Inspect descriptors in the language's own-key order, following the getter edge before the
  setter edge of an accessor, then inspect the prototype slot.
- For example, start at the guest call instruction with its arguments already on the stack.
  The root has two own data properties, one referring to itself and the other to a child
  with no own properties.
  Both have the same manifest-certified intrinsic prototype.
  The call consumes 13 units across 1 for the instruction, 2 for dispatch, 4 for processing
  the two ordinary objects, 2 for the descriptors, 2 for their reference edges, and 2 for
  the prototype slots.
  A call budget of 13 returns successfully to the next instruction boundary.
  A budget of 12 fails at the child's prototype slot debit and publishes no change.
  For a second call, use a root with null prototype and a single accessor descriptor whose
  getter and setter alias the same certified callable.
  The cost is 9 units across 1 for the instruction, 2 for dispatch, 2 for the root, 1 for
  the descriptor, 2 for the accessor edges, and 1 for the null prototype slot.
  With 8 units the call exhausts at the null prototype slot debit.
  Instruction execution before the call and after that boundary has its own fuel cost.
- For native Map point operations, charge 1 unit for normalization of a fixed-width key,
  including Numbers and stable identity references to objects and symbols.
  For a string key of length `L` in UTF-16 code units, charge `1 + ceil(L / 16)`.
  BigInt keys require a size-sensitive debit based on canonical magnitude length before
  inspecting or encoding the magnitude. Complete that table with the BigInt operations.
  Debit key work and the following logical operation cost before entry lookup or mutation.
  Normalize a string key from its stored length and contents, with no guest coercion.
  Entry selection uses an exact canonical key under the map contract.
  The abstract operation does not scan collision candidates or compare strings past the
  key length. Use length metadata or a bounded comparison before touching longer content.
  This bound applies to guest key work. Physical index comparisons and their count are
  adapter concerns.
  Charge 2 units for `get` or `has`, and 4 for `set` or `delete`, whether a key is
  present or missing.
  For `size`, charge 1 unit with no key charge, and for empty construction, charge 2
  units with no key charge. Iterable construction, explicit traversal, `clear` and
  `Map.groupBy` require their own operation and size-dependent charges.
  These units are in addition to the instruction and native dispatch debits.
  For `get`, they cover returning the stored value cell or reference.
  The schedule specifies which logical value operations require a separate size debit.
  Compute it from logical size metadata and apply it at the same point for cached, inline,
  and separately stored values.
  Gate bulk materialization on the corresponding debit or an independent host limit.
  For example, `map.get("needle")` at its call instruction charges
  `1 + 2 + (1 + ceil(6 / 16)) + 2 = 7`.
  With 6 units it exhausts before entry lookup.
  The same call on a one-entry or million-entry Map costs 7 units whether warm or cold.
  This schedule prices logical Map work.
  Physical lookup costs and the requirement to avoid unrelated entry materialization
  belong to the [persistent map contract](../nodes/persistent-map.md).
  It does not prescribe a count of SQLite operations across collection sizes.
- Initially cap one guest string at 1,048,576 UTF-16 code units, the call stack at 1,024
  active guest frames, and each native traversal at 65,536 pending records and 65,536
  visited entries.
  Specify separate delivery and checkpoint-group limits for changed records.
  Apply each quota before insertion or allocation and allow an exact-boundary use.
  Remove frame and traversal records at their specified logical release points.
  Specify quotas on logical sizes for each collection, array, buffer, view, job queue,
  suspended continuation set, and staged checkpoint group.
  Count a shared buffer once in backing-storage quotas while tracking view records separately.
  Record the final limits in the applicable slice's quota table.
- Price guest job enqueue and dispatch, async continuation resume, promise reactions,
  native array work, and buffer allocation, copying and traversal.
  Charge by scheduled events and by logical elements or bytes visited.
  Deduct costs before each operation or bounded chunk.
  Define charges for sparse arrays, aliased or overlapping views, and byte operations
  using logical sizes and overlap semantics independent of representation.
  Native and WASM execution must implement the same scheduled events and boundaries.
  Engine-specific instruction counts measure physical work separately.
- Price iteration by the specified steps, including `next`, reads of entry contents,
  collection insertion, callback dispatch and iterator closing where they occur.
  A user-defined iterator can continue indefinitely. Debit each step before advancing and
  debit guest callbacks, accessors, proxy traps and other reentry under the same budget.
  Other scalable built-ins need independent work boundaries, including RegExp execution,
  BigInt arithmetic, ordering and sorting, and recursive parsing and serialization.
  Define costs by reproducible semantic events, including observable comparison or
  callback order. Where ES2025 permits multiple observable orders or unit sequences,
  the execution profile fixes one permitted order and its scheduled events.
  When exact future work cannot be computed cheaply, debit bounded steps.
  A host implementation of a built-in must enforce the same limits and exhaustion boundaries.
- At entry, reject incompatible artifacts and out-of-range budgets before guest
  execution.
  At each instruction or native phase, debit its fixed charge before performing
  semantics.
  After the fixed debit, apply language-specified exceptions for invalid operands, then
  check logical resource quotas and debit the dynamic charge before allocation, traversal,
  or mutation.
  When a dynamic charge cannot be represented or exceeds the remaining balance, report
  fuel exhaustion without applying that charge.
  Where the same step would fail a quota and a dynamic fuel debit, the quota wins.
  Preserve the consumed fuel at a failed charge point and report the applicable cause.
- Meter logical translations, native work, and persistent guest access by schedule events
  independent of physical storage caches and host timing.
  Record storage failures, host cancellations, and host timeouts as operational outcomes.
  Fuel and logical quota traps roll back the active delivery's writes and syscalls.
  A live retry preserves earlier quiescent deliveries staged in the same group and starts
  the failed delivery from its original state with a fresh budget. A group abort or process
  loss requires replay from the committed frontier.
  Include each delivered budget in replay inputs. A retry may raise the failed delivery's
  budget.
  After uncertain publication, reconcile the checkpoint before re-execution or output release.
  An unresolved external promise can remain pending at quiescence; its next delivery starts
  with a fresh budget and drains the jobs runnable for that delivery.
  The consumer can group quiescent deliveries without refreshing fuel inside a delivery.
  Defer cooperative slicing in the first profile.

## Registry work before locking the schedule

Before accepting each later slice, publish its additional instruction and native charge
points, quotas, release boundaries, and exact-budget vectors. The
[registry blocker](../holes/wire-registries.md) remains open for the full profile.
Fix logical consumption points for variable-size inputs, syscall payloads, and
values read through a Map reference.
Use the same charge point for all representations and document host byte limits for
phases outside guest fuel.
Define deterministic quota sizing and release, including repeated writes, insert-then-delete,
and variable-size persistent records.
Prefer quotas on logical entries with retained charges until the defined delivery or checkpoint boundary where feasible,
so physical page splits and cache eviction cannot change the outcome.
Use the public outcomes in the [turn contract](../nodes/turn.md) for deterministic fuel
exhaustion, named resource exhaustion and operational failures.
Compare per-delivery accounting on deterministic replay.
Persisting an async continuation at quiescence follows the checkpoint contract. Cooperative
slicing within an unfinished delivery remains deferred.

## Alternatives

- Debit a source-level event stream, preserving source-level counts across compiler
  optimization and alternate bytecode representations.
  This requires each compiler to emit equivalent logical events.
- Charge selected allocations to fuel in addition to hard quotas.
  This changes both the first failing budget and diagnostics when limits coincide.
- Allow cooperative slicing in the first profile.
  This requires a continuation contract that preserves one unfinished delivery, its budget,
  ordering, and cancellation behavior.

## Sources

- ecma262
