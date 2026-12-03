---
id: object-descriptor-family-admission
kind: decision
target: rust
status: convention
affects: [OBJDESC-REFERENCE-1, OBJDESC-KEYS-1, OBJDESC-READ-1, OBJDESC-CONVERT-1, OBJDESC-DEFINE-1, OBJDESC-FAIL-1, OBJDESC-WORK-1, OBJDESC-ABI-1, OBJDESC-QUAL-1, INTRINSIC-OBJECT-DESCRIPTORS-ID-1, INTRINSIC-OBJECT-DESCRIPTORS-SHAPE-1, INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1, INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1, INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1]
sources: [upstream:ecma262-property-descriptor-conversion, upstream:ecma262-object-descriptor-definition, upstream:ecma262-object-descriptor-reflection, upstream:ecma262-ordinary-own-property-keys]
---

# Admit native Object descriptor operations as a coherent successor

## Decision

The [profile 60 candidate](../nodes/object-descriptor-guest-family.md) admits
`Object.getOwnPropertyDescriptors`, `Object.defineProperties`, and the descriptor
map argument to the existing `Object.create`.
Correct the observable insertion order of singular descriptor results on the
successor as part of their common conversion.
The [profile 59 baseline](../registries/object-descriptor-family-baseline.md)
records both the missing operations and old descriptor result order.
Preserve those earlier authenticated semantics, including the unsupported
two-argument route for `Object.create` when properties differ from undefined.
Carry forward the shapes, field attributes, ordinary transitions and concrete
exotics already admitted by profile 59.
Keep profile 59 Code, checkpoint and manifest admission independent.

Use the existing [ordinary descriptor library](../nodes/object-descriptors.md)
beneath the existing guest/native boundary.
The host owns bounded key snapshots, current own selection, guest conversion
order, exotic definition and transaction effects.
Normalize guest descriptor objects once into bounded patches before applying
bulk definitions.
Keep source descriptor reflection separate from Get and target definitions
separate from Set.
Store complete descriptor results as ordinary objects with the existing wire
formats.

The candidate adds two canonical native function identities to manifest v26.
`Object.defineProperties` has name `defineProperties` and length 2.
`Object.getOwnPropertyDescriptors` has name `getOwnPropertyDescriptors` and
length 1.
Each inherits `Function.prototype`, has native call, absent construction,
an empty scalar slot list and exactly own keys `length`, `name` in that order.
The callables and each added Object property are frozen under the existing
lockdown flags.
Insert `defineProperties` immediately before `defineProperty`, and insert
`getOwnPropertyDescriptors` immediately after `getOwnPropertyDescriptor` and
before `getOwnPropertyNames`.
Preserve every inherited own row's relative order, descriptor flags, canonical
identity, prototype link and global recipe.
V27 contains the 229 v26 identities plus these two exact names.
A V26 lookup of either new name fails.
The locked leaf must prove inverse predecessor ID projection and preserve all
inherited recipes and symbol identities.

The existing native hardener remains the metadata-based operation for admitted
byte views. Explicit descriptor materialization is a different operation with
keys, payload reads and bounded result storage accounting.
An oversized explicit request traps without producing a partial guest result,
including for sparsely backed large views.
The bound carries over to nested descriptor calls through guest getters.
Keep the [owner-selected frozen method override behavior](prototype-overrides.md)
and the unchanged standards harness results separate from diagnostics.

## Alternatives

Paired read and definition permit a receiver to reproduce an ordinary shape,
including non-enumerable accessors and Symbol keys, without incidental getter
execution.
This is an existing hardening ecosystem dependency.
A local compatibility workaround with only a singular loop would have to
duplicate ordering, patch retention and failure semantics.
Defining a property immediately after its conversion would observably leak
partial definitions during subsequent property map getters.
Delegating the map to assignment would also invoke unrelated inherited setters.

Array slice and includes remain meaningful missing standard methods.
Their hole, species or equality semantics warrant a separate graph increment.
Proxy, detached and resizable buffers, and additional TypedArray element kinds
likewise require separate role and runtime admission.
