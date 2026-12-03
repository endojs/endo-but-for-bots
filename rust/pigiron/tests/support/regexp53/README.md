# Profile 53 RegExp predecessor fixtures

Produced with the native SQLite VM at revision
`1e4c4dcabf307c489915d4d466aa94a5affab74b`.
The producer created a profile 53 compartment at identity 1 with `out` tagged 53,
compiled and installed the three supplied source files in setup, replay, unsupported order,
and executed the setup delivery before publishing revision `parked`.
The replay Code is preserved separately for byte-for-byte verifier and compiler checks.

On the original VM the unsupported constructor delivery returned `Rejected`.
The replay then consumed 218 credits on `pigiron-script-work-53` and published
one message, `[53]`.
The acceptance test records the original parked and replayed point digests.
