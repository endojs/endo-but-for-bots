---
id: aggregate-error-profile
kind: decision
target: rust
status: decided
affects: [LANG-PROFILE-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1, METER-RESOURCE-1]
---

# AggregateError profile choices

## Decision

Register the successor as profile 27, with unchanged v12 manifest identity and
the single-byte Heap object header value `19`.
Reserve one additional feature bit and distinguish the base and consumer checkpoint formats.
The profile planning review approved the reservation, manifest reuse and entry limit for this
engineering milestone.

Use a maximum of 65,536 collected entries per constructor invocation and charge one
credit per admitted append, in addition to iteration and Array materialization.
The limit aligns with the existing Promise.all collection bound, without sharing its
state or reported resource name.
Use the iterable-spread precedent for bounded canonical Value bytes and aggregate entries.
The invocation budget is 8,388,608 bytes. The delivery budget is 131,072 entries and
16,777,216 bytes across all live AggregateError lists. This uses a separate counter from
spread and Set composition. Check both limits before each append and count repeated
occurrences even if storage physically shares them.

## Alternatives

Extending old tuples would silently change what already-admitted code can execute.
A new compact intrinsic selector would change an existing canonical identity.
With no explicit list limit, retention could grow to the general engine limits even
if the iterator spends little fuel per value.
An entry cap alone admits multi-gigabyte retention when values are large strings.
Charging only at final Array creation cannot bound retention before done or an abrupt step.
Retaining values by move or rooted reference keeps append work constant. Incremental
staging before exhaustion is safe only as private, bounded list state with the same
accounting. Early allocation of an Array or index records changes the allocation failure
boundary and the specified work order.
A different limit or debit changes the failure boundary and requires updates to the
schedule vectors.
