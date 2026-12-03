---
id: bigint-integration-boundary
kind: decision
target: rust
status: convention
affects: [bigint-integration-roadmap]
sources: [upstream:ecma262, upstream:ecma262-bigint-arithmetic]
---

# BigInt Script and durability admission

## Decision

Keep the standalone arithmetic contract independent of Script admission. The
[open integration node](../nodes/bigint-integration-roadmap.md) records the guest
behaviour and evidence required for release. Select the profile, logical resource
policy, and Code, heap, and transfer compatibility together before admitting a
guest-visible slice. Keep ordinary ECMAScript abrupt completions catchable and
apply the [delivery rollback boundary](../nodes/meter.md#requirements) to fuel and
logical quota traps. Use the same logical limits, fuel outcomes and persisted
mathematical values on native and WASM.

## Alternatives

Bundling a guest admission with the isolated arithmetic qualification would leave
coercion, resource outcomes and persisted values outside that qualification.
Admitting native and WASM under separate logical limits would make the same
artifact and checkpoint observe a different resource outcome after transfer.
Versioned intermediate slices remain possible once their observable surfaces and
compatibility are specified.
