---
id: consumer-pin-format
kind: decision
status: convention
affects: [PIN-CODEC-RECORD-1, PIN-CODEC-KEY-1, PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1]
---

# Fixed-width records for retained consumer resolvers

## Decision

The consumer invocation extension selects one Root-space namespace per checkpoint lineage.
It must be possible to recover or release one retained resolver by serial number without
reading the other retained resolvers. Use the exact key prefix, nonzero 128-bit serial,
record version and field widths in the [codec contract](../nodes/consumer-pin-codec.md).
A separately addressable issuance high-water mark survives pin deletion so a later retain
cannot reuse a serial from the committed history. Rollback before publication preserves
the old mark and live pins together. After a lost acknowledgement the durable head
determines which generation the consumer recovers.

Encoding fixes the size of each point and preserves all permitted bit patterns.
A decoder checks length before reading fields. The VM checks authority, the live resolver
and its home using the same store view. The consumer chooses when to retain or release
a pin and when to publish the group, as defined in the
[consumer message registry](../registries/consumer-message-delivery.md).

## Alternatives

A single record containing every pin makes one resolver lookup depend on the total pin
count. Recycling a released serial also requires a durable generation discriminator to
keep a previously issued token distinct from a later one.
