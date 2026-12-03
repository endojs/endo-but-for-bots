---
id: script-string-char-code-at
kind: registry
target: rust
depends: [string-char-code-at, intrinsic-manifest-v20, script-bigint-arithmetic, script-wire-evolution, heap, store, sqlite]
affects: [STRCCA-ABI-1, STRCCA-FUEL-1, STRCCA-QUAL-1, INTRINSIC-STRCCA-ID-1]
---

# Candidate native String.prototype.charCodeAt tuple

| Field | Native development candidate |
| --- | --- |
| Script profile | 48 (StringCharCodeAt48) |
| Header after PIGIRON with NUL | 02 00 30 00 01 00 00 00 00 00 00 00 |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint | 48 |
| Base work schedule | pigiron-script-work-48 |
| Realm manifest | locked-realm-bootstrap-v20 |
| Consumer invocation checkpoint | 48+consumer-invoke-1 |
| Consumer invocation work schedule | pigiron-script-work-48+consumer-invoke-1 |

Inherit profile 47's complete Script grammar, instruction set, Value and
continuation layouts, limits and digest domains. The new profile header is
included in authenticated Code bytes. Preserve all retained defaults and the
browser selector. Select this tuple explicitly for native development.

Match the checkpoint, schedule, profile and manifest before selecting the
reference codec or executing. Encode the new identity as the existing named
native reference `07 11` followed by the 27 UTF-8 bytes of
`String.prototype.charCodeAt`, without a terminator or compact selector. Keep the
enclosing framing and retained reference names and bytes. Base Script work uses the base schedule and
consumer invocation uses the extended schedule when enrolled.
Originating tuples govern artifact, checkpoint and transfer encoding.
Authenticate the relevant tuple before execution or transfer publication,
including for checkpoints with ordinary code only. Reject mixed Code,
grants, schedules and references on mismatched tuples.
SQLite open authenticates the tuple, then validates a saved property reference
at its first normal decode, before use or guest publication. Typed transfer
validates its complete image before publication. Preserve the existing
point-read cost independent of unrelated saved properties.

Check the method reference stored in ordinary properties and dormant bound state.
Run both base and extension flows, fresh-process reopen and transfer, even when
the original persisted program has returned. Re-run a predecessor history
through its own selector and compare retained Code, fixture data and work.
No opcode, Value tag, flag, resume phase or grammar production is allocated.
