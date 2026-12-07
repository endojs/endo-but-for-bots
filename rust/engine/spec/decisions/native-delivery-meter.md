---
id: native-delivery-meter
kind: decision
status: convention
affects: [IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-ACC-COPY-1, IH-DLV-WORK-1, IH-DLV-IDENTITY-1]
sources: [ironhorse-baseline]
---

# Price one native delivery

## Decision

Use the [experimental accounting contract](../nodes/native-delivery-accounting.md).
Keep the existing raw unit and whole receipt convention, moving the receipt boundary to
the entire delivery.
The engine uses the pinned U1 schedule for native byte-view hardening.
Its schedule identity differs from meter 10 even where the weights agree.
Give the combined delivery policy its own persisted publication identity.
Standalone U1 heaps use the ordinary U1 compatibility checks.
Meter-10 heaps and retired publication profiles require their matching historical reader.

The initial copy price reuses one built-in work step per byte and a logical chunk charge.
The pinned weights in `ironhorse-meter/src/lib.rs` are 16,384 raw units for a built-in step,
eight-byte alignment, a 16-byte header and one raw unit per charged allocation byte.
This is a provisional calibration for an explicitly endowed operation.
Vary view length and backing size independently before deciding any release price.
Record a new definition and recheck dependants if this calibration changes.

## Alternatives

Rounding each job separately loses fractional work.
Rounding the lifetime meter before taking a difference lets a prior input change the bill.
Pricing physical I/O or actual allocator capacity exposes cache and platform choices.
A new price table for the entire VM would also change unrelated guest costs.
