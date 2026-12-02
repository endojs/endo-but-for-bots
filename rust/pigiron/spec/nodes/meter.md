---
id: meter
kind: behaviour
depends: [language]
---

# Deterministic execution metering

## Contract

Fuel counts specified guest work.
A delivery (crank) and all runnable jobs it activates share one budget until the queue is empty or
execution exhausts a limit. An unresolved external promise can remain pending at quiescence.
Resuming it on a later delivery uses that delivery’s budget.
Checkpoint grouping does not change these accounting boundaries.
It is distinct from limits on live memory, call depth, persistent data, and queued work.
The engine enforces the published budget schedule on every execution path, including
operations implemented natively.
Fuel measures work specified by the execution profile and gives no wall-clock guarantee
for the host, compiler, backend store, or external service.

The accounting record is logical.
The width and canonical representation of fuel counts belong to the selected schedule and
artifact contract.

```ts
export interface FuelAccounting {
  readonly schedule: string;
  readonly budget: bigint;
  readonly consumed: bigint;
}

export type MeterTrap =
  | { readonly kind: 'fuel-exhausted'; readonly fuel: FuelAccounting }
  | {
      readonly kind: 'resource-exhausted';
      readonly resource: string;
      readonly fuel: FuelAccounting;
    };
```

## Requirements

- **METER-SCHEDULE-1** — Versioned fuel schedule.
  Every admitted program MUST execute under an identified, compatible fuel schedule.
  The schedule MUST assign nonzero cost to execution paths that can repeat indefinitely.
  It MUST define units for instruction execution, size-dependent work, and each native
  operation that can consume guest-controlled resources.
  Equivalent execution from the same logical state, artifact, inputs, and budget MUST charge
  the same fuel across engines implementing that schedule, regardless of optimization,
  cache state, host architecture, or storage backend.
  Budget arithmetic MUST be checked and exhaustion MUST be detected before a debit can
  underflow or wrap.
  The schedule and an execution observation or replay record MUST distinguish fuel used from resource-limit
  failures and ordinary guest exceptions.

- **METER-NATIVE-1** — Size-dependent and native work.
  Work MUST be charged in terms of reproducible logical inputs or events before the work is
  allowed to consume an unbounded resource.
  The schedule MUST define charges and sizing units for strings, numeric representations,
  objects and properties, buffers, guest-triggered admitted-program lookups, and job queues to
  the extent exposed by the profile.
  Native calls MUST charge for traversal, copying, conversion, comparison, callback dispatch,
  or other guest-scalable work in addition to the dispatch itself.
  An operation whose total cost cannot be calculated cheaply before it starts MUST debit
  bounded chunks before processing them.
  Cost estimation MUST itself be bounded or charged.
  Guest callbacks and native-to-guest reentry MUST share the active delivery’s fuel.
  An implementation MAY optimize its work while preserving scheduled debits and observable
  exhaustion boundaries.
  The logical fuel for a native Map point operation MUST depend on its operation and key
  units independent of entry count, cache state, and unrelated entry materialization.
  An explicit traversal MAY inspect the full collection and MUST debit the scheduled
  iterator, entry and callback work. Libraries with guest-controlled loops, recursion,
  comparison or backtracking MUST enforce fuel and resource limits within that work.
  The [persistent map contract](persistent-map.md) specifies the separately testable
  cold-wake I/O requirement.

- **METER-HARDEN-1** — Graph and descriptor work.
  A schedule MUST charge `harden` for work over graph nodes and edges, including prototypes
  and own property descriptors, under the supported hardening policy.
  Repeated references MUST account for the cost of inspecting each edge, even when its target
  has been visited.
  Traversal MUST bound or meter its pending work and visited state.
  It MUST terminate on cycles and MUST exhaust deterministically for cycles, aliases, and
  large descriptor sets.
  Any traps or callbacks permitted by the hardening policy MUST debit the same delivery budget.

- **METER-RESOURCE-1** — Logical resource limits.
  The profile MUST specify units, scope, and enforcement points for each supported execution
  resource limit, including value size, live guest state, operand and call frames, queued jobs,
  backing-buffer bytes, and staged checkpoint data.
  Enforcement MUST include transient allocations and native traversal state when those can be
  controlled by a guest.
  A resource unit MUST be independent of allocator overhead and implementation layout.
  Guest-triggered sizes and lengths MUST be validated before allocating or materializing the
  associated data.
  The engine MUST distinguish an exhausted logical quota from a host allocation or storage
  failure.
  If a quota depends on reclamation or clearing a queue, the schedule MUST define the
  observable reclamation points.

- **METER-BOUNDARY-1** — Exhaustion, rollback, and retry.
  Fuel exhaustion and logical resource exhaustion MUST terminate the active delivery at a
  deterministic execution boundary.
  Guest exception handlers MUST NOT be able to suppress the termination and continue
  executing with an exhausted budget.
  Rollback MUST preserve committed state and discard writes and staged outbound syscalls in
  the rollback scope defined by [delivery execution](turn.md).
  Fuel used and the terminal result MAY be reported without making staged guest state
  externally observable.
  A live retry MUST start from the failed delivery's original state, including earlier
  quiescent deliveries in the same group, with a fresh budget. The consumer MAY increase
  the budget for the retried input.
  Following group abort or process loss, replay begins at the committed frontier.
  Resolving indeterminate publication follows the [turn contract](turn.md).
  Recovery MUST NOT execute a published input again just to release committed output.
  If host time slicing is available, it MUST preserve budget usage, guest-visible ordering, and
  atomic publication.
  A pause MUST NOT end the delivery or expose provisional state.

- **METER-HOST-1** — Host resource boundary.
  The engine MUST document which work falls outside guest fuel, including reading compiler
  artifacts, physical storage, trusted host calls, and waiting for external input where
  applicable.
  Identify separate enforcement boundaries for input validation, artifact verification,
  store recovery, and result encoding.
  Host limits protecting these phases apply independently of guest fuel.
  Guest-triggered logical access can incur a scheduled debit even when the physical reads
  fall outside guest fuel.
  Where the engine performs both logical guest work and host work for the same operation,
  guest accounting MUST remain independent of physical I/O timing and cache behavior.
  Operating-system failures, cancellation, host timeouts, and similar operational causes MUST
  be distinguishable from deterministic fuel exhaustion.
  The fuel contract MUST NOT claim to bound backend latency, arbitrary host capability work,
  wall-clock time, or operating-system resource contention.

## Vectors

- **METER-SCHEDULE-1** — Replay the same committed state and artifact with budget exactly equal
  to the scheduled successful execution cost, then with one unit less.
  The first run succeeds and the second exhausts at the scheduled debit.
  Repeat across cold and warm caches and alternate backends and compare results and fuel observations.
  Accept a budget of 18,446,744,073,709,551,615 and reject the next integer at admission
  under the proposed unsigned 64-bit schedule.
  Check that subtracting a scheduled debit from an insufficient balance leaves it unchanged.
  Run the constant Script `1;` at budgets 2, 1 and 0. Compare the outcomes and debit
  boundaries with the [golden fuel traces](../registries/fuel.md#golden-fuel-traces-for-1).
- **METER-NATIVE-1** — Compare short and long strings through the same operation and equivalent
  native and explicit callback paths with calibrated budgets.
  Verify variable-sized work and callback instructions debit before a budget overrun.
  Compare a bulk Uint8Array copy on cold and warm backing buffers, including overlapping
  views. Meter logical bytes processed before each bounded chunk.
  Repeat equivalent scheduled operations on native and WASM execution paths when supported,
  comparing fuel, quiescence, syscalls and exhaustion boundaries.
  Run a bounded-prefix case in a native that processes input incrementally and confirm it
  cannot scan or allocate the entire oversized input to estimate its cost.
  At the guest call instruction for `map.get("needle")`, with callee, receiver, and
  argument already on the stack, 7 units suffice under the proposed schedule.
  Six units exhaust before the entry lookup.
  Compare a one-entry fixture, a warm million-entry fixture, and a cold-wake
  million-entry fixture with the same present key and value.
  The lookup result and call fuel match.
  A missing key has the same dispatch and lookup charge.
  Repeat with a long string value and verify that the point lookup charge stays fixed
  while a subsequent scheduled value operation debits its separate size-dependent cost.
  Compare cold and warm value representations at the exact budget for that operation and
  one unit below it.
  A fixed-size lookup key paired with stored keys that have long common prefixes still
  has key work bounded by its own length.
  Compare fixed-width keys with BigInt keys of increasing magnitude across equivalent
  cold and warm Maps. For an iterable Map constructor, exhaust while requesting its next
  item or invoking an adder. Confirm that earlier quiescent deliveries remain staged and
  that retry at the original state reproduces iterator and callback effects once.
- **METER-HARDEN-1** — Begin at the call instruction with its arguments already on the
  operand stack.
  Use a root with a self-edge and a child edge and give both objects the same locked
  intrinsic prototype.
  Under the proposed schedule, a 13-unit call budget succeeds and a 12-unit budget
  exhausts at the child prototype slot debit.
  Repeat with warm caches and verify identical exhaustion and no publication.
  Run the fuel decision's aliased getter and setter fixture with budgets of 9 and 8 units.
  The first succeeds and the second exhausts at its null prototype slot.
  Check a shallow-frozen root with a mutable child, a custom prototype, and a symbol-keyed
  descriptor without a manifest shortcut.
- **METER-RESOURCE-1** — Independently reach exactly the specified value length, maximum
  frame count, traversal capacity, and persistent overlay limit.
  At each limit allow the exact-boundary operation and fail the next unit before oversized
  state is created.
  Also test exact limits for queued jobs, backing-buffer bytes, and view lengths.
  Compare a fixed-prefix operation that exceeds its logical quota and its dynamic fuel
  balance with the same operation one unit before the fixed debit can succeed.
  Under the proposed priority, report the quota after a successful fixed debit and report
  fuel exhaustion when the fixed debit fails.
  Test reclamation at the specified boundary, then inject a backend or host allocation
  failure and check that it reports an operational failure.
- **METER-BOUNDARY-1** — Update a persistent binding, then exhaust fuel and verify a fresh
  read sees the previously committed binding.
  Where guest `try` is available, exhaust inside a `try` block and check that guest catch
  and finally code cannot continue execution.
  Stage a syscall, then exhaust fuel in a promise job and verify that no rolled-back
  syscall escapes. Compare this with an input that reaches quiescence with an unresolved
  external promise, then resumes it on a later delivery with a fresh budget.
  Repeat with two quiescent deliveries in a checkpoint group to exercise its rollback scope.
  Retry only the failed delivery in the live driver with adequate fuel. Separately abort
  the group or lose the process before retrying, then replay the entire group from its
  committed frontier. Compare the resulting state and ordered syscall batch with an
  uninterrupted run using adequate fuel from the start. Each syscall appears once in
  the durable batch.
  If slicing is enabled, replay the successful run with several slice sizes and compare fuel,
  state, effects, and ordering.
- **METER-HOST-1** — Repeat a logically identical delivery with immediate and delayed storage
  completion, then inject a storage failure or trusted-host cancellation.
  Successful variants produce identical fuel values.
  The operational failures remain identifiable and never masquerade as fuel exhaustion.

## Registry

The [primitive fuel registry](../registries/fuel.md) defines the complete accounting rules
for the constant Script slice. The [fuel decision](../decisions/fuel-model.md) gives
engineering defaults and examples for later slices. Each slice requires exact instruction
and native tables and complete quota rules before its acceptance.

## Decisions

- [fuel-model](../decisions/fuel-model.md)

## Open questions

- Which per-operation debits, resource limits and reclamation rules complete the proposed schedule?
- Does the engine expose cooperative slicing or restrict recovery to explicit delivery retry?
- Which public fields report accounting and causes per delivery and per checkpoint group?

## Sources

- ecma262
