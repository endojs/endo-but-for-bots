---
id: native-uint8array-harden-contract
kind: decision
status: decided
affects: [IH-U8H-SEM-1, IH-U8H-WORK-1, IH-U8H-RESUME-1]
sources: [ecmascript, hardenedjs-site]
---

# Native view behavior and work

## Decision

The pilot covers fixed-length attached native Uint8Array views with standard
prototypes in the native SQLite profile.
Ordinary hardening applies throughout their expando graph, while the view retains indexed
access to shared mutable storage.
Hardening work depends on ordinary object graph edges, independent of the number of indexed
bytes in the view or its backing buffer.
The caller chooses when to checkpoint.
Restoring a compatible checkpoint carries the hardening observations into the next process.
The pinned JavaScript and Hardened JavaScript sources provide the typed-array and hardening
background.

## Meter release and persistence

The engine uses the pinned `ironhorse-meter-U1` release for native view admission and
execution charges.
It preserves the meter-10 cost weights and charges the fixed Uint8Array hardening walk
for the ordinary property graph.
The heap container and paged-store schema numbers continue to describe the existing encodings.
Restore checks the meter release name and weights independently of those schema numbers.
Ordinary U1 heaps use the current compatible readers.
Meter-10 heaps require their matching historical reader.

## Alternatives

The alternatives are to freeze indexed bytes or to charge for visiting them.
Freezing the backing data would break writes through shared views.
Charging for indexed enumeration would tie hardening receipt and scratch use to view size
even when the graph being frozen is identical.
The pilot selects explicit view admission so other integrity operations keep their established
behavior.
