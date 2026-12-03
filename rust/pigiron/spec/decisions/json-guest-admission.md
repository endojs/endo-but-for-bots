---
id: json-guest-admission
kind: decision
target: rust
status: convention
affects: [JSON-INTRINSICS-1, JSON-PARSE-1, JSON-REVIVER-1, JSON-STRINGIFY-SETUP-1, JSON-STRINGIFY-VALUE-1, JSON-STRINGIFY-TRAVERSAL-1, JSON-AUTHORITY-1, JSON-WORK-1, JSON-RESTART-1, JSON-QUAL-1, INTRINSIC-JSON-ID-1, INTRINSIC-JSON-LIFT-1, INTRINSIC-JSON-SHAPE-1, INTRINSIC-JSON-GLOBALS-1, INTRINSIC-JSON-QUERY-1, INTRINSIC-JSON-ROUTE-1]
sources: [upstream:ecma262-json-parse, upstream:ecma262-json-stringify]
---

# Scope the guest JSON family to edition 16

## Decision

The [guest JSON contract](../nodes/json-guest-family.md) specifies the namespace
and both edition 16 functions for the reserved successor to profile 60.
Section 25.5 admits exactly two reviver arguments and does not define raw JSON
objects or a source-text context for the reviver.
Guest callable hooks are a part of this family.
All guest-visible work runs through the normal native call and delivery rules.
The parser produces data under the JSON grammar, with fresh ordinary objects and
arrays and the existing String and Number representations.
Serialize current property values through the guest property model.
Use [manifest v28](../nodes/intrinsic-manifest-v28.md) to lock the three canonical
identities and the namespace property recipes before activating them.
ECMA-262 edition 16 sets the namespace, methods and tag values.
PigIron applies the existing frozen namespace policy used for Reflect, with a
static protected binding and immutable own descriptors.
An edition 16 JSON increment does not by itself admit new exotic types or host
endowments.

The work schedule still needs a concrete owner decision informed by bounded
execution measurements. Validate its maximum live transient state across native
reentry and its charges for numeric conversion, key work and output amplification
before admitting the reserved tuples for execution.
A stopped delivery follows [ordinary replay](../nodes/turn.md).

## Alternatives

A primitive-only conversion would omit reviver, replacer, coercion, accessor and
toJSON behavior prescribed by the edition.
Reusing the ordinary guest source evaluator would require an independently
verified data-only gate and special object initializer semantics. The JSON call
must work without acquiring guest code-admission authority.
A serializer that pre-reads values or treats every repeated identity as cyclic
would change observable property reads and the result for acyclic aliases.
