---
id: proxy-slot-transition
kind: decision
status: convention
affects: [proxy-slots, PROXY-SLOTS-LINKS-1, PROXY-SLOTS-KIND-1, PROXY-SLOTS-REVOKE-1, PROXY-SLOTS-INACTIVE-1, PROXY-SLOTS-ERROR-1]
---

# Typed revocation plan

## Decision

Use a pair of typed reference slots for a live proxy and a reference-free variant
for a revoked proxy.
Represent the internal method presence separately from that pair.
The Rust helper plans replacement of the revoker slot and proxy slots after one
successful read of the named proxy.
It propagates a read error unchanged and yields no plan for an inactive revoker.
The embedding controls the transaction and encodes the replacement records.
If the embedding supplies an already revoked proxy record, the helper still
plans to clear the revoker and preserves the proxy's kind.
The embedding checks cross-record validity before returning a record to the helper.

## Alternatives

Independent optional target and handler fields would allow a half-revoked proxy in
the typed state, requiring another check at each use.
Letting the helper publish both changes would couple it to the embedding's
transaction and value representation.
