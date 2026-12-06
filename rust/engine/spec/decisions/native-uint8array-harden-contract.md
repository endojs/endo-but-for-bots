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
Reopening carries those observations into the next process and preserves the consumer's
publication authority.
The pinned JavaScript and Hardened JavaScript sources provide the typed-array and hardening
background.

## Experimental meter schedule

The default build keeps `ironhorse-meter-10` and its existing admission and charging
policy.
The opt-in Cargo feature `ironhorse-vm/native-view-harden` forwards to the meter crate
and selects the experimental `ironhorse-meter-U1` schedule.
The meter crate owns the flag used for both native view admission and the persisted
schedule name, so a unified Cargo feature graph selects one policy and identity.
The experimental schedule preserves the existing cost weights and changes where the
fixed Uint8Array hardening walk charges work.
Container and store schemas stay as they are, and each build refuses stored machine
state carrying the other schedule name even though the weight digests match.

## Alternatives

The alternatives are to freeze indexed bytes or to charge for visiting them.
Freezing the backing data would break writes through shared views.
Charging for indexed enumeration would tie hardening receipt and scratch use to view size
even when the graph being frozen is identical.
The pilot selects explicit view admission so other integrity operations keep their established
behavior.
