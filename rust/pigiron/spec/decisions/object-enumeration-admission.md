---
id: object-enumeration-admission
kind: decision
status: needs-owner
affects: [OBJENUM-WORK-1, OBJENUM-PROFILE-1]
sources: [upstream:ecma262-enumerable-own-properties]
---

# Object enumeration shares the Proxy work limits and uses per-step charges

## Decision

Use the existing Proxy OwnKeys caps and the shared reentrant scratch allowance.
Adopt the [candidate charges](../registries/object-enumeration-qualification.md#key-value-and-result-work)
for descriptor and Get observations, collection, indexed definitions, allocation
and the copied key in an entry Array. The registry derives the working amounts
from corresponding predecessor operations. These amounts and the shared
retention rule can change which deliveries fit a grant or scratch budget.

The predecessor's manifest isolation, canonical Value identity, deterministic
metering, and strict original Test262 accounting already apply.
The [development reservation](../registries/object-enumeration-qualification.md#native-development-reservation)
assigns a private native base tuple for this working policy.
A revised policy that changes observable debits or limits requires a separate
tuple for persisted state. Release selection and enrollment remain separate from
native development.

## Alternatives

Use a separate enumeration scratch limit for each call. Nested getters could
multiply that allowance up to the call-depth limit, and the proposed shared-width
reentrancy boundary would no longer hold.

Use one upfront debit per snapshotted key instead of separate visit and result
phases. That would charge filtered and future keys before their work occurs,
changing consumed work on early guest throws and the operation at which a
one-short grant aborts.
