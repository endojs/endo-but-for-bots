---
id: intrinsic-metadata-provider
kind: behaviour
target: rust
world: open
prefix: INTRINSIC-PROVIDER
depends: []
---

# Native intrinsic metadata provider

## Contract

The native engine resolves intrinsic metadata through the frozen finite inventory for the
selected profile.
The [realm lockdown requirement](realm.md#requirements) defines when the intrinsic graph is
installed, and the [release intrinsic inventory](../registries/intrinsic-release.md) defines
its required closure.
All compartments in an isolate use the shared Realm and its provider.

## Requirements

- **INTRINSIC-PROVIDER-STORAGE-1** — Bounded retained lookup metadata.
  After lazy initialization of the finite manifest for a selected profile, permanently
  retained intrinsic metadata in the provider and the engine's manifest adapter MUST remain
  bounded by that manifest, independently of the number and spellings of queries.
  This covers object and descriptor access, initial global recipes, scalar slots,
  well-known symbols and protected-name checks, including misses.
  The provider and adapter MUST NOT intern guest-provided spellings.
  A hit may resolve to a spelling already in the frozen inventory.
  Caller-owned results and temporary computations may use storage that is released.
  Native reference addresses are outside the contract.
  Durable guest data is governed by the [store contract](store.md).

## Vectors

Apply the [workload history comparison](workload-measurement.md#requirements) to initialized
providers using fixed admitted queries and distinct rejected names.
Account for provider-retained metadata separately from caller-owned results and diagnostic
storage.
Use a deterministic bound from the retained representation and warm call paths or measure
retained native allocations across repeated calls.

## Decisions

The [intrinsic manifest interface](../decisions/intrinsic-manifest-interface.md) defines
the division of responsibilities between immutable metadata and the engine.
The [retention decision](../decisions/intrinsic-metadata-retention.md) establishes the bound
for successive queries.

## Open questions

Profile 62 registration tracks the
[warm lookup qualification](../registries/proxy-guest-qualification.md#warm-intrinsic-metadata-lookups).
