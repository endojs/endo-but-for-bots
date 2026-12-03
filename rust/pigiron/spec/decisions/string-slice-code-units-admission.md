---
id: string-slice-code-units-admission
kind: decision
target: rust
status: convention
affects: [STRCU-ABI-1, STRCU-COMPAT-1, STRCU-FUEL-1, STRCU-FUEL-2, STRCU-QUAL-1, INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1]
sources: [upstream:ecma262-integrity, upstream:hardenedjs, upstream:ecma262-string-built-in-metadata]
---

# Stage the two strict String methods under an independently qualified successor

## Decision

Follow the existing native successor convention for the two methods.
Put the added identities and locked descriptors in the
[v19 manifest](../nodes/intrinsic-manifest-v19.md).
Use the [native profile 45 development tuple](../registries/script-string-slice-code-units.md)
for authentication and metered replay. Profile 44 provides the immediate native
predecessor and uses the same v18 manifest as profile 43.
Release selection requires separate qualification and review.
Apply the same frozen intrinsic policy and resource limits already used by this VM.
Reuse the native entry and metered coercion debits and charge counted String
copies before materialization. Each fromCharCode argument's debit covers its
conversion dispatch and one bounded unit append. This keeps fuel stops at
deterministic call positions and keeps previously enrolled histories on their
existing work and reference schedules.

## Alternatives

Adding the methods to the existing manifest would change previously enrolled
realms and accept additional dormant references under older authenticated tuples.
Installing Test262-only properties would omit normal reflection, dispatch and
persistent value handling.
Charging the full output before converting the first argument would allow later
arguments to prevent earlier hooks from running. Charging output after conversion
would require another pass or report a debit after the work it purchases.
