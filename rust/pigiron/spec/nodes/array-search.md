---
id: array-search
kind: behaviour
target: rust
world: closed
prefix: ARRSEARCH
depends: [array-reduction, reflect-call, proxy-guest-family, object-enumeration-guest-family, fuel-balance]
sources: [upstream:ecma262-array-forward-search, upstream:ecma262-array-backward-search, upstream:ecma262-array-search-from-index, upstream:ecma262-array-search-strict-equality, upstream:ecma262-array-search-same-value-zero, upstream:ecma262-reflect-array-like-length, upstream:ecma262-reflect-to-length]
---

# Native Array search

## Contract

A future explicit opt-in native successor supplies three Array.prototype methods.
They use ordinary synchronous Call with an arbitrary admitted receiver and actual
argument count.
The [qualification registry](../registries/array-search-qualification.md) specifies the
development boundary and vectors.
The [admission decision](../decisions/array-search-admission.md) specifies how the
runtime should reuse predecessor operations.

## Requirements

- **ARRSEARCH-INTRINSIC-1** Install distinct canonical native function identities
  `Array.prototype.indexOf`, `Array.prototype.lastIndexOf` and `Array.prototype.includes`
  on the locked Array prototype in the successor manifest.
  Each is callable and nonconstructible with no own prototype property.
  Each inherits Function.prototype and has its exact own name and length 1.
  Install each method as a nonwritable, nonenumerable, nonconfigurable own data
  property and apply the predecessor locked function metadata and protection policy.
  Include the new own keys in the successor manifest's exact ordered inventory.
  Property lookup, descriptor reflection and binding must converge on the same
  authenticated identity, with separate dispatch for the three methods.
  Earlier tuples preserve their intrinsic inventories and reference validity.
- **ARRSEARCH-ENTRY-1** Apply ToObject to the supplied receiver and retain that object
  for the invocation.
  Null and undefined throw TypeError.
  Primitive boxes use the inherited Realm path, including String UTF-16 indexed
  behavior.
  For an object, retain its identity, including a Proxy or an indexed exotic.
  Get `length` once with that same receiver and apply ToLength via ordinary ToNumber.
  Use the captured integer in the range 0 through 2^53 − 1.
  If zero, return −1 for the index methods or false for includes, before any
  conversion of the second argument.
  The search element defaults to undefined and requires only equality, with no
  coercion or guest hook.
  Ordinary argument evaluation precedes native entry, and the method uses only
  the first two actual arguments.
  Propagate the first abrupt completion immediately.
- **ARRSEARCH-START-1** After the nonzero length check, apply ToIntegerOrInfinity
  to the second argument except for omitted lastIndexOf, whose starting index is
  length minus one.
  An explicitly supplied undefined converts to zero, including for lastIndexOf.
  Follow ordinary number-hint coercion and ToNumber, including TypeError for BigInt
  and Symbol, truncation toward zero, mathematical zero for NaN and either signed
  zero, and preservation of both infinities.
  For forward search, positive infinity or a nonnegative start at or beyond length
  completes with a miss.
  Negative infinity starts at zero and a finite negative value starts at
  max(length + n, 0).
  For backward search, negative infinity or a finite n below −length completes
  with a miss.
  A nonnegative n, including positive infinity, starts at min(n, length − 1).
  A remaining negative n starts at length + n, including index zero for n = −length.
  Bound the converted Number against the captured length before narrowing to a
  cursor so large finite values and infinities never wrap or saturate into a visit.
- **ARRSEARCH-VISIT-1** Walk one candidate index at a time within the captured range,
  forward for indexOf and includes and backward for lastIndexOf.
  Generate the exact decimal String key, with no Array-index or host-size cap.
  For the index methods, perform a live HasProperty and, only on true, a separate
  live Get using the retained object as receiver.
  For includes, perform Get at each index, including a hole.
  Inherited nonenumerable values and accessors count, and a terminal
  integer-indexed miss follows the inherited exotic operation.
  Use standard Proxy dispatch and invariant checks, including when a Proxy occurs
  on the prototype chain.
  A has trap can mutate the property or revoke the Proxy before the separate Get.
  A false has result skips Get. Includes does not dispatch has for the index.
  Observe live mutations to properties, descriptors, prototypes and Proxy state
  at later visits, while retaining the captured length.
  Traverse via point operations without own-key enumeration, value prefetch,
  dense range allocation or a bulk proof of absence.
- **ARRSEARCH-EQUAL-1** On each reached comparison, use IsStrictlyEqual for the
  index methods and SameValueZero for includes.
  Both equate either sign of zero, compare String by UTF-16 units and BigInt
  numerically, and compare Symbols, objects and callable objects by identity.
  NaN matches NaN only for includes.
  Distinct types stay distinct and comparing an object does not invoke its
  coercion methods or Proxy traps.
  A hole produces undefined for includes when Get resolves to absence; an index
  method skips the same hole while it can match a present undefined.
  Return immediately on the first match in traversal order, with the exact
  Number index for the index methods and true for includes.
  Exhaustion produces the method's miss value.
- **ARRSEARCH-WORK-1** Meter before each reached native step that does work.
  Inherit delivery, call, argument transfer, receiver conversion, length and
  property costs.
  Independently account for each visited index, the reached Get, prototype and
  Proxy steps and equality including String and BigInt width.
  Costs and accepted-prefix effects are independent of point backing, physical
  sparsity and cache state.
  Use the [candidate debit sequence](../registries/array-search-qualification.md#candidate-work)
  for qualification before assigning a schedule identity.
- **ARRSEARCH-REPLAY-1** Retain bounded invocation-local search state across nested
  guest calls under the existing delivery, depth and value bounds.
  A caught guest abrupt completion leaves earlier ordinary effects visible.
  A delivery resource stop rolls back the failed delivery and preserves earlier
  accepted deliveries and their replay frontier.
  Reopening an admitted lineage preserves saved methods and their aliases,
  including bound or captured references.
  Validate each new native value against the authenticated originating tuple at
  the existing validation boundaries.
  Use existing Value and point layouts and introduce no persisted cursor,
  continuation, result object or native job.

## Vectors

Use the [qualification vectors](../registries/array-search-qualification.md).
The native VM owns behavior and persistence coverage.
A future generated manifest leaf can qualify static shape and inventory
independently of the integrated runtime.

## Decisions

[Reuse VM traversal and metered comparison](../decisions/array-search-admission.md).

## Open questions

The [qualification registry](../registries/array-search-qualification.md) tracks
profile assignment and the evidence still needed for each route.
The [Array compatibility frontier](../holes/array-compatibility-frontier.md)
and [release inventory](../registries/intrinsic-release.md) cover the remaining family.
