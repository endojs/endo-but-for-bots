---
id: cold-map-lookup
kind: decision
status: decided
affects: [MAP-INDEX-1, WAKE-FIXTURE-1, WAKE-HIT-1, WAKE-MISS-1, HEAP-COLLECTION-1, STORE-POINT-LOOKUP-1, SQLITE-POINT-LOOKUP-1]
---

# Waking a vat to retrieve one Map value loads only the needed objects

## Decision

A cold lookup in a native JavaScript Map with one million object values is a required
persistence acceptance case. Waking the vat and retrieving one object must leave the other
values in the backing store. Index and entry decoding must also remain bounded so a bulk
rebuild cannot make the guest call appear cheap.
A cold miss must load no value bodies. Both cases include work done while opening the
store and when publishing the result.

## Alternatives

Using a guest-maintained secondary store or an application serialization hook changes the
program the owner asked to exercise. Building a process-local cache by scanning the Map during
startup moves the same work into vat wake, which is inside the measured operation.
