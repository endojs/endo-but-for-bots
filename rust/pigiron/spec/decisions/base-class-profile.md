---
id: base-class-profile
kind: decision
target: rust
status: convention
affects: [LANG-PROFILE-1, AOT-FORMAT-1, AOT-VERIFY-1, HEAP-RECORDS-1, METER-SCHEDULE-1, BASECLASS-ROLE-1, BASECLASS-RESUME-1, BASECLASS-SCOPE-1, BASECLASS-STORE-1, BASECLASS-METER-1, BASECLASS-QUAL-1]
sources: [upstream:ecma262-class-evaluation, upstream:ecma262-class-call, upstream:ecma262-class-construct]
---

# Public base class profile

## Decision

Assign Script profile 32, wire 1, and fresh checkpoint formats
`32` and `32+consumer-invoke-1`.
A class allocates ordinary guest objects within the existing locked Realm.
Both tuples use the unchanged `locked-realm-bootstrap-v15` manifest.
Use `pigiron-script-work-32` and consumer delivery schedule
`pigiron-script-work-32+consumer-invoke-1`.
The [ABI registry](../registries/script-base-class-abi.md) fixes the role, wire, state and meter.
Publish and qualify the tuple through the native runtime first.

Encode three class-specific function entry roles using previously reserved function flags.
Create constructor entries only from a verified class site.
Reserve a synthetic default body whose executor path performs receiver allocation only.
Use class-only internal attachment paths for methods and persist their actual home identity.
Keep regular closures and the existing function kinds.
A separate companion makes the verified class entry, formation site, class prototype,
and captured class scope agree before any constructor or member body executes.
A private per-frame builder carries definition progress over suspended element names.
Checkpoint only verifier-derived dimensions and fixed-width points.
Maintain a lifecycle on the constructor companion so failed facts can remain in a
committed heap without conferring class-call authority.

This stage admits no heritage or instance initialization plan.
The parent [release registry](../registries/script-classes.md) tracks derived construction,
`new.target`, public fields and static blocks, and private elements.
Keep those cases in the full release inventory with their independent dispositions.

## Alternatives

Inferring constructor authority from an ordinary Function would let ordinary closures
reach the wrong entry path or omit the fixed class prototype.
A native function table entry for every default constructor would duplicate dynamic
identity, names and captures in the intrinsic mechanism.
A private guest operand would require new Value encodings and establish new escape
paths through the general operand stack.
