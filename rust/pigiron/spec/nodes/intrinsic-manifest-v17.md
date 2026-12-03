---
id: intrinsic-manifest-v17
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V17
depends: [intrinsic-manifest-v16]
sources: [upstream:ecma262-async-generator-function, upstream:ecma262-async-generator-objects, upstream:ecma262-async-generator-iterator]
---

# Locked intrinsic manifest v17

## Contract

Lift v16 bijectively to `locked-realm-bootstrap-v17`.
Every v16 prototype, descriptor, ordered key, symbol, global recipe, protected name
and dispatch role is preserved. Extend the graph by precisely these eight identities.
Every new object is nonextensible and has no scalar slot. All listed own properties
are data descriptors with writable, enumerable and configurable false. The listed
order is the exact Reflect.ownKeys order.

| Canonical ID | Prototype ID | Call / construct role | Ordered own properties |
| --- | --- | --- | --- |
| `AsyncIterator.prototype` | `Object.prototype` | Absent / absent | Symbol.asyncIterator = AsyncIterator.prototype[@@asyncIterator] |
| `AsyncIterator.prototype[@@asyncIterator]` | `Function.prototype` | Native / absent | length = 0, name = "[Symbol.asyncIterator]" |
| `AsyncGenerator.prototype` | `AsyncIterator.prototype` | Absent / absent | constructor = AsyncGeneratorFunction.prototype, next = AsyncGenerator.prototype.next, return = AsyncGenerator.prototype.return, throw = AsyncGenerator.prototype.throw, Symbol.toStringTag = "AsyncGenerator" |
| `AsyncGenerator.prototype.next` | `Function.prototype` | Native / absent | length = 1, name = "next" |
| `AsyncGenerator.prototype.return` | `Function.prototype` | Native / absent | length = 1, name = "return" |
| `AsyncGenerator.prototype.throw` | `Function.prototype` | Native / absent | length = 1, name = "throw" |
| `AsyncGeneratorFunction.prototype` | `Function.prototype` | Absent / absent | constructor = InertAsyncGeneratorFunction, prototype = AsyncGenerator.prototype, Symbol.toStringTag = "AsyncGeneratorFunction" |
| `InertAsyncGeneratorFunction` | `InertFunction` | ThrowTypeError / ThrowTypeError | length = 1, name = "AsyncGeneratorFunction", prototype = AsyncGeneratorFunction.prototype |

The first ID denotes %AsyncIteratorPrototype% and the third denotes
%AsyncGeneratorPrototype%, also written %AsyncGeneratorFunction.prototype.prototype%.
The names in the table are internal canonical names. There are zero new globals,
zero new well-known symbols and no AsyncIterator constructor. AsyncGenerator
likewise has no constructor global or independent constructor identity. Its inherited
constructor lookup follows the listed edge to the ordinary function prototype
object. The dynamic function constructor is reachable by the separate edge from
that object. The inherited inert constructor contract applies before dynamic source
processing. The async-from-sync wrapper and its prototype remain abstract internal roles.
The identity method is generic and returns its exact receiver, including primitives
and undefined. No intrinsic prototype has a source generator brand.

Use the [v16 Rust interface](intrinsic-manifest-v16.md#rust-contract) with revision-local
IDs, shared types, an `Id::from_v16` lift and `Id::as_v16` projection. The enumeration
is the byte-sorted merge. Lookup uses exact UTF-8 IDs, exact UTF-16 string keys
and registered symbol identity. Generate the leaf from an independent specification
of this table and compare the output against independently authored expectations.

## Requirements

- **INTRINSIC-V17-ID-1** — Every predecessor identity round-trips and exactly the
  eight listed canonical identities lack a predecessor projection.
- **INTRINSIC-V17-SHAPE-1** — Verify every added identity and edge, ordered keys,
  descriptors, dispatch role, v16 projection and zero new globals or protected names.

## Vectors

Compare the complete merged enumeration, projection and rebuilt descriptors.
Traverse each alias from source generator instances and compare it with canonical
lookup. Probe exact names against spelling, case and trailing-NUL variants.
Observe both inert dispatch paths and their pre-source ordering, the identity method
on primitives and objects, and all nonconstructible method roles. Compare distinct
source objects and shared locked intrinsic identities across admitted compartments
before and after restart.

## Decisions

[Proposed Script profile 41](../decisions/async-generator-profile.md) selects v17.

The prototype and constructor property edges form cycles. Reserve every shared
identity before resolving edge targets in bootstrap, then freeze the complete
graph. A manifest ID has no per-compartment home or activation. A source
closure, instance, request capability and drain callback each retain the home
required by their separate owning record.

For row 41 the inherited native lockdown binding checks the supplied argument
count before returning undefined. Every nonempty list, including one explicit
undefined, throws TypeError without coercion or graph mutation. Keep
Function.prototype's ordinary native behavior separate. Retained profile 40
continues its historical dispatcher behavior and fuel schedule. Test no
arguments, one undefined and an object with a throwing coercion hook on
both lineages. This enforces REALM-LOCKDOWN-1 without adding a manifest ID.

## Open questions

None. The generated v17 leaf and its independent checks are pending.
