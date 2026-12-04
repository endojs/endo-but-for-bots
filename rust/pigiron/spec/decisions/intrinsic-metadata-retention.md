---
id: intrinsic-metadata-retention
kind: decision
status: convention
affects: [INTRINSIC-PROVIDER-STORAGE-1]
---

# Retained intrinsic metadata

## Decision

Use the selected profile's finite intrinsic inventory to bound the metadata retained by
the native provider and its VM adapter after initialization.
Guest-chosen query names can grow without limit over successive deliveries.
A lookup miss therefore cannot require permanent storage proportional to the names queried.
Callers may allocate their own results, and the provider may use temporary working storage.
Canonical guest identities come from the selected manifest and survive restart.
The provider may move or rebuild its internal native representations within the storage bound.

The [resource ruling](../holes/intrinsic-manifest-v29-amended-retained-storage.md) records an
implementation that returned correct immutable contents while retaining one new allocation
per lookup.
The [provider qualification](../registries/proxy-guest-qualification.md#warm-intrinsic-metadata-lookups)
records how to measure the differential and audit the underlying storage bound.

## Alternatives

A cache with a fixed capacity also satisfies the bound if its keys and values fit within
the declared maximum retained storage across both hits and misses.
Reference-address equality catches the specific allocation in the resource ruling.
A portable provider can also satisfy the bound with a bounded pool of distinct addresses.
