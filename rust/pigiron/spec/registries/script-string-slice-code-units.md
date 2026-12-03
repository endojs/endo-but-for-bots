---
id: script-string-slice-code-units
kind: registry
target: rust
depends: [string-slice-code-units, intrinsic-manifest-v19, regexp-guest-lookahead-v2, script-regexp, script-spread, script-reflect-call, script-wire-evolution, fuel]
affects: [STRCU-COMPAT-1, STRCU-FUEL-1, STRCU-QUAL-1, INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1]
---

# Native Script String methods development ABI

Reserve the following opt-in native development tuple for the two String methods.
Its immediate predecessor is the [native RegExp-only development profile 44](../nodes/regexp-guest-lookahead-v2.md).
Profiles 43 and 44 both select the complete v18 locked manifest.
Profile 45 carries profile 44's RegExp admission, matching, projection and
persistence rules, and adds the String methods under the
[v19 manifest](../nodes/intrinsic-manifest-v19.md).
This assignment records a development contract for explicit native selection.
Preserve the inherited default and browser selectors.
Release selection requires independent review and qualification.

| Field | Value |
| --- | --- |
| Script profile | 45 (StringCodeUnits45) |
| Header after `PIGIRON\0` | `02 00 2d 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Checkpoint | `45` |
| Script work schedule | `pigiron-script-work-45` |
| Manifest | `locked-realm-bootstrap-v19` |
| Consumer invocation extension checkpoint | `45+consumer-invoke-1` |
| Consumer invocation extension work schedule | `pigiron-script-work-45+consumer-invoke-1` |

Inherit Script wire and consumer extension routing from profile 44.
Authenticate the corresponding base or extended tuple before using its
manifest or tariff, including for reference validation, SQLite reopen and
typed checkpoint transfer. Use the base schedule for Script work and the
extended schedule for invocation work in the extension. Select the exact
enrolled tuple and keep earlier artifacts, histories, admission and schedules
on their original tuples. Reuse inherited Value, instruction and metadata
framing. This delta allocates no new opcode, Value tag, resume phase or flag.

On a fresh SQLite open, authenticate the checkpoint tuple before dispatch.
Decode an ordinary saved property against that tuple's selected manifest when the VM
first reads it, as required by the [heap contract](../nodes/heap.md#requirements).
A raw alteration that substitutes a newer native reference in a predecessor property
must fail at or before that decode, before guest use or effect publication.
A negative test should select the altered property and verify the unchanged checkpoint.
Opening a valid checkpoint remains independent of the count of unrelated properties.
A typed logical import validates its complete incoming image before publication.

Use the [String algorithm and metering contract](../nodes/string-slice-code-units.md)
and the [String Test262 qualification registry](string-slice-code-units-test262.md).
A working VM still needs native Cargo and independent metadata evidence,
native guest conformance, exhaustion and coherence evidence, cross-profile
and cross-compartment controls, SQLite reopen, typed checkpoint transfer,
deterministic replay, and the exact Test262 inventory.
Retain the [profile 44 native qualification gates](regexp-test262-lookahead-v2.md).
Keep development results and release approval distinct.
RegExp protocol work, any pending Unicode result-projection decision, and
general runtime source evaluation are governed by their own scope and gates.
