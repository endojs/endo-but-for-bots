---
id: script-durable-set
kind: registry
target: rust
depends: [script-boxed-scalars, script-bound-functions, script-iterators, script-symbols, persistent-set, set-order-records, intrinsic-manifest-v11, ecma262-set]
affects: [LANG-PROFILE-1, LANG-SET-1, LANG-OBJECTS-1, AOT-LINK-1, AOT-VERIFY-1, AOT-RESTART-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, TURN-REPLAY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Durable Set core

| Profile and artifact ABI | Wire version | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Durable Set (24) | 1 | 1 | 16777215 | 24 | `pigiron-script-work-24` | `locked-realm-bootstrap-v11` |

Require exactly bits zero through twenty-three.
Header offsets 10 and 16 contain `18 00` and `ff ff ff 00` respectively.
Select this tuple explicitly on a fresh group at an administrative safe point.
Apply it through trusted compilation, precompiled artifact admission, grants,
checkpoint opening and transfer. Reuse the current reference, frame, grammar,
instruction and operand encodings, admitting canonical intrinsic names only
through the selected manifest. No runtime compilation or host collection calls.
Check the complete [consumer format](consumer-message-delivery.md) before selecting
the base Script tuple. Existing histories keep their profile, manifest, record
encodings and budgets. Opening an earlier checkpoint does not migrate it.

## Guest execution

A Set call without NewTarget throws TypeError before examining arguments.
Construction uses OrdinaryCreateFromConstructor with the effective NewTarget and the
shared Set prototype fallback. Get its prototype once, preserving errors and bound
NewTarget substitution. Allocate a fresh extensible ordinary Set with empty SetData.
For missing, undefined or null input, return before reading add.
For any other input, Get add once from the created Set and check callability before
getting its synchronous iterator. Call the captured adder once per yielded value with
the new Set as receiver and that value as its only argument. Ignore its result,
including for duplicate input. On adder abrupt completion perform IteratorClose
with the original throw completion. Acquisition, stepping and value extraction
propagate their own throws without invoking return. Preserve the inherited
IteratorClose precedence for a throwing return getter or method. Use the normal
delivery failure channel for fuel, quota and store failures.
Guest `class` and `Reflect.construct` admission retain their separate dispositions.

Check SetData for add, has, delete, clear, size, forEach and both iterator factories.
Set.prototype has no SetData. Changing a genuine Set's prototype does not remove
its brand. A borrowed method rejects an ordinary forged receiver or Map, even if
its properties and prototype match.
Point operations have no guest conversion hooks. An omitted element is undefined.
Add returns the receiver for both new and existing members. A duplicate leaves
size and position intact. Has and delete return Boolean membership and prior
membership respectively. Size returns the live count as a Number. Clear removes
the currently live members and returns undefined. Hardening keeps the ordinary
wrapper frozen and leaves SetData mutable. Membership does not recursively harden
element objects. Object.prototype.toString uses the inherited tag protocol.
There is no Set-specific fallback tag if the prototype chain no longer supplies it.
The species getter returns its exact receiver without a brand check.

Values, keys and Symbol.iterator resolve to a single canonical function named
`values`. Entries is distinct. Each produces a fresh iterator.
The iterator's next method requires its own Set Iterator brand, distinct from Map,
Array and String iterators. The inherited iterator method returns its receiver.
Each next returns a fresh ordinary result with value then done, and exhaustion
returns undefined and true. A live undefined has done false.
Entries yields a fresh two-element Array containing two copies of the same
selected value or reference. Use the execution realm's result and array intrinsics.

Use the live successor of the saved ordinal on each active step.
Each iterator starts before the first insertion, sees additions before exhaustion,
skips deleted positions and sees a delete followed by reinsert at the new position.
Clear preserves ordinal monotonicity, so an active iterator can see additions
after any number of clears, even after yielding the former last entry.
A next that finds no successor completes permanently and releases its source edge.

ForEach checks the brand, then callback callability even on an empty Set.
Select and copy the element reference and advance the local continuation position
before the callback. Call with (value, value, set) and the specified thisArg
(undefined when omitted). Each next selection sees current staged state after callbacks,
including nested invocations, repeated clear and delete with reinsert.
Guest callback throws propagate the exact value. ForEach uses internal traversal
and ignores all replaceable methods and accessors on the receiver. Return undefined
on normal exhaustion. The synchronous traversal has no saved forEach state after return.
An await inside an async callback uses inherited async semantics and the callback's
immediately returned Promise is ignored.

## Release scope

The ES2025 methods difference, intersection, isDisjointFrom, isSubsetOf,
isSupersetOf, symmetricDifference and union remain release targets.
No stubs, host delegates or source exclusions are introduced for those names.
They need GetSetRecord's size coercion and ordered property access, direct
iteration of a set-like keys result with method-specific closing, correct branch
and result order under guest mutation, and bounded, transactional result building.
The successor [Set Composition registry](script-set-composition.md) admits all
seven methods in profile 25.
They do not depend on species lookup, classes or BigInt admission.
BigInt remains independently deferred. WeakMap and WeakSet have distinct
retention and ephemeron requirements and are outside this profile.

## Work schedule

Apply inherited instruction, native dispatch, guest call, ordinary prototype lookup,
iterator protocol and delivery rules. These are additional native debits in
execution order. For a dynamic Symbol, use the inherited one-credit identity probe
after key normalization and before point lookup for add, has and delete, or after
selecting the order record and before returning or passing the element to guest code.
Validate once per selected element, including when it is copied into both entries
array slots or passed as both forEach element arguments. Debit once per logical step even if an adapter resumes asynchronously.
Predecessor operations retain their previous charge rules.

| Phase | Additional work |
| --- | --- |
| Set call or construct | One before checking NewTarget, one before empty Set allocation. |
| Iterable construction | One before the adder Get, one before iterator acquisition, one before each step attempt (including done), and one before each adder dispatch. Charge the inherited protocol work for Get, iterator step, close and Call separately. |
| add, has, delete | One before receiver validation, then canonical element encoding costs one plus one per started 16 UTF-16 code units for String, or one for a fixed-width value. Debit before normalization. Then two for has or four for add or delete before the point lookup, for either hit or miss. |
| size and species | One before the brand and size read, or one before returning the species receiver. |
| clear | One before receiver validation, then a single checked debit equal to the current live count before staging the clear. |
| values or entries factory | One before brand validation and one before allocating the iterator with its initial cursor. |
| next | One before iterator brand validation covering cursor and successor selection including done. |
| forEach | One before receiver validation and the subsequent callback callability check, one before each successor attempt (including exhaustion), and one before each callback dispatch in addition to the inherited Call charge. |
| Selected live element | One before reading the order point plus one per started 64 UTF-16 code units for a selected String before processing its contents after bounded framing. Entries and forEach use the same decoded element twice. A reference requires no body read. |
| Next result and optional pair | One before allocating each object, and one before initializing each of its two data properties. Allocate and initialize the pair before the result. |

At fixed width and after native entry, a yielding values next takes five credits,
a yielding entries next takes eight, and an exhausted next takes four.
Physical reads, cache warmth, deleted positions and retired ranges do not affect
these debits. Fuel exhaustion or a deterministic quota failure rolls back this delivery's
membership, cursor movement, allocations, globals, jobs, frontier and output.
Previously sealed deliveries survive in the current group. A staging, read or rollback
failure invalidates the entire unpublished group under the [store contract](../nodes/store.md).
Recovery resumes from the durable checkpoint, including publication reconciliation when
the consumer lost an acknowledgement.

## Native qualification

Use the [persistence and cold-read vectors](../nodes/persistent-set.md), the
[record validation vectors](set-order-records.md), and the
[official shard](durable-set-test262.md). Exercise exact fuel and one-below
budgets at construction, adder invocation, point lookup, clear, selected record,
pair/result writes and forEach callback. Exercise the one-time adder Get and close precedence through the
internal construct path with a controlled effective NewTarget when an independent
Script feature would be required to express it. Use ordinary guest construction
for reachable cases, including step and value accessor throws. A failed attempt must replay with the
same starting cursor and exact successful effects once.
Check a first-class constructor and borrowed methods, distinct from syntax-site
calls. Check canonical identity and sharing through admitted compartments, both
before and after native SQLite restart. Reject cross-profile grants, canonical
names, and relabeled checkpoints, including the extended format. Exercise a
retained resolver whose typed reply drives mutations on the already checkpointed
Set and advances an iterator over that Set. Preserve the inherited release parity
requirement and compare native results, fuel and publication boundaries against
supported target transfer and reopen when qualifying the complete profile.
