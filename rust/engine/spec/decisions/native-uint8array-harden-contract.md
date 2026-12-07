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

## Meter release and persistence

The engine uses the pinned `ironhorse-meter-U1` release for native view admission and
execution charges.
It preserves the meter-10 cost weights and charges the fixed Uint8Array hardening walk
for the ordinary property graph.
The heap container and paged-store schema numbers still describe the same encodings.
Restore checks the meter release name and weights independently of those schema numbers.

| Stored state | Reader |
| --- | --- |
| Ordinary U1 snapshot or paged heap | Current engine with matching format, boot and host identity |
| Ordinary meter-10 snapshot or paged heap | Historical meter-10 executable |
| Native delivery history | Executable and program with the exact recorded publication profile |

The combined delivery policy has a separate publication profile.
It binds the meter release and a conservative source fingerprint along with the program,
boot policy, store version and delivery settings.
Promoting U1 changes the source fingerprint, so previous native delivery histories still
need the corresponding historical executable.
An incompatible restore must fail before guest execution or durable writes.

Cargo can omit the engine for an XS-only build.
The former native feature names are retained as build aliases for existing commands.
They select no alternate guest behavior, charge or release.

## Alternatives

The alternatives are to freeze indexed bytes or to charge for visiting them.
Freezing the backing data would break writes through shared views.
Charging for indexed enumeration would tie hardening receipt and scratch use to view size
even when the graph being frozen is identical.
The pilot selects explicit view admission so other integrity operations keep their established
behavior.
