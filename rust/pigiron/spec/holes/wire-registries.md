---
id: wire-registries
kind: hole
about: [AOT-FORMAT-1, AOT-VERIFY-1, METER-SCHEDULE-1, HEAP-RECORDS-1, HEAP-INTRINSICS-1, REALM-LOCKDOWN-1, TURN-DELIVERY-1]
found-by: spec-author
class: clarification
status: open
blocks: true
blocks-reason: Independent encoders and cost checkers need the same registries before these units can be locked.
---

# Assign the remaining wire tags, instruction semantics and fuel costs

The proposed header and two scalar examples constrain the format, but two teams could still
choose different opcodes for a return, different capture layouts or different costs for a
property lookup. The wider instruction set and heap codecs also need exact tags and field widths.
Cross-platform native operation costs must be reproducible from the observable inputs.

## Resolution

Publish the instruction and record registries, their valid domains, stack/control-flow effects,
the intrinsic manifest with identities and descriptors, and the associated fuel events.
Record complete golden bytes for an empty script, a closure capturing a cell and its checkpoint,
plus exact and one-unit-short execution traces. Use an independently derived checker to compare
them. Apply this gate per covered slice.
The literal artifact, fuel and checkpoint-store registries supply the first fixtures.
The [Script wire](../registries/script-wire.md), [execution](../registries/script-execution.md)
and [heap point records](../registries/heap-point-records.md) registries extend coverage to
ordinary closures, lexical cells, compartment grants, byte storage and native Map lookups.
The [Promise codec](../nodes/promise-codec.md) specifies records for pending reactions and jobs.
The [closure checkpoint vectors](../registries/closure-checkpoint-vectors.md) define the
artifact, retained closure and captured-cell comparisons for profile 26.
Full v1 compatibility still requires the remaining instructions, builtin manifest, persistent
continuation records and release-profile fuel vectors.

The manifest must enumerate all reachable shared and per-compartment built-ins, property
keys, descriptors, prototype links, call and construction behavior, and any canonical state
that can be restored from the engine. Include getters, setters, function objects and error
prototypes. Enumerating globals alone leaves observable behavior and storage identity open.
Each golden fixture must name its language, artifact, manifest, heap and fuel versions.
