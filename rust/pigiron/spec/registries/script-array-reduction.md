---
id: script-array-reduction
kind: registry
target: rust
depends: [array-reduction, intrinsic-manifest-v23, script-async, script-wire-evolution, heap, store, sqlite]
affects: [ARRRED-ENTRY-1, ARRRED-VISIT-1, ARRRED-ACCUMULATE-1, ARRRED-WORK-1, ARRRED-REPLAY-1]
---

# Native Array reduction

| Field | Native development candidate |
| --- | --- |
| Script profile | 53 (`ArrayReduction53`) |
| Header after PIGIRON including NUL | `02 00 35 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `53`, `pigiron-script-work-53` |
| Consumer invocation checkpoint and schedule | `53+consumer-invoke-1`, `pigiron-script-work-53+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v23` |

Provision the tuple explicitly on a fresh native lineage.
Inherit the profile 52 grammar, verifier, Code and grants, digest domains, limits and
layouts, including ordinary named async function expressions.
Each predecessor continues to select its own behavior, manifest and reference codec.
There are no new opcodes, flags, Value tags, point layouts or native continuation kinds.
The explicit browser fixture selectors exercise both profile 53 checkpoint formats.

The new frozen own methods of the canonical Array.prototype are nonenumerable and use the
locked realm's final descriptors.
Each function inherits Function.prototype, is callable with its exact own name and length
1, has no own prototype property, and has no [[Construct]].
Member, descriptor and inherited lookup all recover the same canonical callable for each
method within the isolate.
The existing named native reference format encodes each as `07 11` followed by its exact
UTF-8 name in the existing framing.

| Native name | UTF-8 length |
| --- | ---: |
| `Array.prototype.reduce` | 22 |
| `Array.prototype.reduceRight` | 27 |

## Metering vectors

Apply the [native reduction requirements](../nodes/array-reduction.md) for entry,
directional traversal, accumulator handling and meter ordering.

The following subcall budgets start at native entry with a preallocated null-prototype
ordinary receiver, numeric own length, Number own elements and a valid callback.
They exclude caller setup.
The fixed entry consumes four credits.
Each hole consumes two credits including the null prototype edge.
Each own hit consumes two credits before any Call.
Use C for the ordinary Call charge with those actual arguments.

| Length, own elements and seed | reduce | reduceRight |
| --- | ---: | ---: |
| 0, no elements, omitted seed (TypeError) | 4 | 4 |
| 0, no elements, explicit undefined | 4 | 4 |
| 2, no elements, omitted seed (TypeError) | 8 | 8 |
| 2, index 1 present, omitted seed | 8 | 8 |
| 2, both present, omitted seed | 8 + C | 8 + C |
| 2, both present, Number seed | 8 + 2C | 8 + 2C |

## Delivery and qualification

Use the native reduction contract for invocation-local state, guest completion,
rollback and authenticated replay.

| Witness | Required observations |
| --- | --- |
| Entry order | Nullish receiver fails before length work. Length getter throws its original value before callback validation. Length coercion can change future indices. A missing or noncallable callback fails even at length zero with an explicit seed. Check both methods on primitive strings and borrowed admitted typed-array receivers. |
| Seeds and direction | Use empty, all-hole and singleton cases with omission and explicit undefined. Use an inherited undefined-valued accessor as the implicit seed. Observe its Get exactly once and no callback for that index. Compare left and right using a noncommutative reducer on sparse input. Check singleton return identity and exact undefined, NaN and signed-zero results. |
| Ordinary invocation | A strict guest callback sees undefined this, four ordered actual arguments and the same receiver object across calls. Extra method arguments have no effect. Exercise member, extracted, bound and reflected invocation, nonconstructibility, and accumulator aliasing. Verify that a returned object with throwing coercion hooks, Promise or iterator is carried through unchanged. |
| Live properties | Delete, add and replace unvisited indices in getters and callbacks in both directions. Shrink and grow length after capture and replace the prototype. Reenter on the same receiver with an aliased accumulator. Check inherited nonenumerable values and terminal integer-indexed misses. A throwing getter or callback prevents all subsequent property work. Poison constructor and species access to verify they are unused. |
| Exact work | Pair exact and one-short budgets at initial and later holes, prototype edges, first seed Get, later Get and callback. Test reduceRight with captured length 9007199254740991 and an immediate callback at index 9007199254740990. Use a huge all-hole input with bounded fuel to detect skipped probes or preflight scanning. Trace identical local point reads with a larger unrelated saved heap. |
| Durable replay | Compare Memory, warm SQLite and cold SQLite with the original Code and grants and equal budgets. Exercise both tuples through a fresh process and typed SQLite handoff. Preserve ordinary and dormant bound or closure references to each callable and accumulator aliases. Compare reply bytes, logical state and fuel. |
| Delivery boundaries | Catch a later guest throw after visible earlier effects and verify those effects after reopen. Separately test an uncaught guest completion under ordinary delivery semantics. Induce later fuel exhaustion after guest mutations and staged jobs or output, check rollback and prior delivery survival, then retry with exact fuel. Inject a store failure and reopen the committed frontier before retry. |
| Profile separation | Reject each new serialized name under predecessor tuples, and reject alternate spelling, stale or mixed manifests, Code, grants, schedules and checkpoint suffixes at their normal authentication boundaries. Re-run profile 52 and earlier Array callback histories under their own selectors with the same artifacts, replies and fuel. |

The [native guest vectors](../../tests/array_reduction53.rs) exercise both methods through
ordinary Script evaluation on MemoryStore and SQLite.
They cover receiver and callback staging, live sparse mutation and reentry, a terminal
integer-indexed miss, large reverse indices, exact hole and seed-width costs, and
rollback after a one-short invocation staged a guest write.
A fresh process reopens the base SQLite tuple, invokes saved bound and captured methods
with its exact MemoryStore replay budget, and commits the resulting accumulator effects.
Run them with `cargo test -p pigiron --features conformance-cli,native-sqlite --test array_reduction53`.

Qualify native vectors independently of the unchanged Test262 originals and their
original harness at the pinned [Test262 revision](../sources.json).
The [Test262 evidence](array-reduction-test262.md) records the original and separate
diagnostic results.
The [release frontier](../holes/array-compatibility-frontier.md) tracks remaining Array
and generic receiver prerequisites.

## Chrome and IndexedDB verification

Headless Google Chrome 158.0.8127.37 ran the [Array reduction fixture](../../browser/array-reduction-fixture.rs)
through the base and consumer checkpoint formats.
The base fixture retains a bound `reduce`, a direct `reduceRight`, and aliases to the
returned accumulators.
The left traversal fills a hole before probing it, and the right traversal replaces
that index before probing it again.
SQLite and IndexedDB agreed on the checkpoint records, the output batches
`[104]`, `[8, 103]`, and `[105]`, and the settlement charge of 703 credits.
The 702-credit attempt left the pending checkpoint and batch intact.
The driver transfers the seed in both directions and starts a fresh browser process
for each phase.

The consumer fixture mutates the sparse receiver through a retained bound reducer,
then reads it via the other reducer before returning byte 106.
SQLite and IndexedDB both charged 1,653 credits and retired the resolver pin.
The driver checks cold browser reopen, typed handoff in both directions, and retained
batch identity after transfer of the retired checkpoint.
The IndexedDB suite also rejects both format labels without a typed validator.
The profile 52 base and consumer browser fixtures passed on the same build.

```sh
cargo build --locked -p pigiron --features browser-cli,native-sqlite --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --bin pigiron-browser --target wasm32-wasip1
PIGIRON_VM_PROFILE=array-reduction node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-array-reduction node rust/pigiron/browser/test-vm.mjs
node rust/pigiron/browser/test-indexed-store.mjs
```
