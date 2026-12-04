---
id: proxy-manifest-admission
kind: decision
status: decided
affects: [INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-REFLECT-1, INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-GLOBALS-1, INTRINSIC-PROXY-QUERY-1]
---

# Shared identities for Proxy, Reflect and Object methods

## Decision

Select [manifest v29](../nodes/intrinsic-manifest-v29.md) for the reserved
[profile 62 tuples](../registries/proxy-native-profile.md).
Use one shared frozen Proxy constructor and retain the existing Reflect namespace and its
three method identities. Place Reflect's complete set of string properties in the order of
the pinned Reflect clauses, followed by its existing Symbol tag property.
Retain the existing Object constructor identity and insert frozen own properties for
`assign`, `isSealed` and `seal` in its method sequence. These guest entry points
exercise the Proxy dispatch boundary for copying and integrity operations. Their
identities are shared, so lookup by extracted function identity and across authorized
compartments follows the same rules as for Reflect.
Order is observable through own-key enumeration and must survive a restart on another host.
Encoding the added objects by canonical name lets checkpoint readers recover the same
shared identities in any authorized compartment without persisting frozen descriptors.

## Alternatives

Extending v28 in place would change guest-visible own keys for an existing checkpoint.
Replacing the Reflect namespace would disrupt identity comparisons with previously obtained
references. Storing per-compartment copies would add heap records for engine-known values.
