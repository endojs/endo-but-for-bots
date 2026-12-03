---
id: proxy-native-integration
kind: decision
status: decided
affects: [PROXY-HARDEN-1, PROXY-DURABLE-1, PROXY-WORK-1]
---

# Native Proxy integration

## Decision

Apply the [realm hardening policy](realm-capabilities.md) through raw brand
recognition during native harden graph validation.
The graph traversal reads ordinary property and prototype edges without guest
dispatch. Discovering any Proxy rejects the entire harden operation before
wrapper mutation. Object integrity operations use ECMAScript guest dispatch and
may invoke traps.

Apply the [commit boundary](commit-boundary.md) to Proxy and revoker records.
Keep target and handler as strong edges while a Proxy is live, and retain its
identity through an active revoker's strong edge.
Publish revocation as one transition removing these three edges while retaining
the Proxy's internal method roles.
A guest throw and an unpublished engine failure use their existing distinct
delivery rules. The quiescent checkpoint contains the resulting durable state
of the slots and has no active trap continuation.

Apply the [realm reentry](realm-capabilities.md) and
[deterministic metering](../nodes/meter.md) contracts to all guest internal
method dispatch. A trap call runs in its own defining compartment with the
active delivery's fuel. Native forwarding, target observations and list work
consume that same budget, including when they execute no guest instructions.
Live captures and temporary buffers share delivery resource limits with nested
work and are released on completion or abrupt exit.

## Alternatives

Using Object.freeze as the harden traversal would expose user traps during
validation and allow guest mutation before rejection.
Continuing to retain the target and handler after revocation would keep
authority alive through otherwise unreachable records.
Charging only guest instructions would leave trapless forwarding, target
queries and list validation outside the deterministic fuel schedule.
