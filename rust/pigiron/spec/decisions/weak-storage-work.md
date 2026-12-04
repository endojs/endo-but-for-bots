---
id: weak-storage-work
kind: decision
status: needs-owner
affects: [WEAK-BOUNDS-1, WEAK-METER-1, WEAK-STATE-1, WEAK-COMPAT-1, WEAK67-FUEL-1]
---

# Weak membership and payload have separate point addresses

## Decision

Use one fixed-width membership record per authorized collection/key pair.
Map membership also frames the length of its separately addressed canonical Value.
Set membership needs no payload. A map update atomically rewrites the affected
membership and value, and map deletion atomically removes both. These addresses
permit has and delete to stay independent of the selected Value's size and
permit get to meter the payload before reading it. Use the deterministic work
table in the behavior node, including the fixed receiver, key and dynamic-symbol
charges and the encoded-payload charge with a 128-byte quantum.

Assign a new opt-in development profile after native profile 66. Freeze its
exact allocations, point codecs, wrapper kinds and manifest together before
permitting admission. The trial tariff and point split apply to private development and measurement.
The outstanding owner decision concerns adoption of this tariff for stable persisted state.

## Alternatives

Put membership and payload in one row with an independently addressable bounded
prefix. This can save a lookup, but it requires proof that has and delete
avoid processing large selected payloads across all supported adapters.
An inline row read that materializes the payload fails the selected point bound.
Charging by storage reads would let warm and cold executions differ, and
flat get and set charges would omit selected variable-width codec work.
