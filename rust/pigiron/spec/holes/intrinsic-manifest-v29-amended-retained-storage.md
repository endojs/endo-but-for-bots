---
id: intrinsic-manifest-v29-amended-retained-storage
kind: hole
about: [INTRINSIC-PROXY-QUERY-1, INTRINSIC-PROVIDER-STORAGE-1]
found-by: adversary-checks
class: decision
status: resolved
applied: [intrinsic-metadata-provider]
evidence: [spec/holes/evidence/intrinsic-manifest-v29-amended/initial-mutation-classified.json, spec/holes/evidence/intrinsic-manifest-v29-amended/resource-address-diagnostic.rs, spec/holes/evidence/intrinsic-manifest-v29-amended/resource-address-diagnostic.json, spec/nodes/intrinsic-metadata-provider.md, spec/registries/proxy-guest-qualification.md, spec/registries/proxy-native-profile.md]
---

# Retained storage during repeated manifest lookup

P249S105 returns an immutable copy of the selected Object record by allocating and
leaking a Box for each call to `object(id)`.
The records compare equal, including their shared descriptor slice.
Safe Rust can distinguish the implementations by comparing addresses after repeated
calls to `object(intrinsic("Object").unwrap())`.
The finite diagnostic obtains one address for the original implementation and rejects
the mutant because it yields additional addresses.
The mutant source shows the allocation is retained for the rest of the process.

The current contract promises immutable contents and defines no retained-storage
bound for lookup.
A long-running caller has reason to rely on bounded retained metadata storage.
The original mutation was classified unpromised under this contract.

## Resolution

INTRINSIC-PROVIDER-STORAGE-1 bounds permanently retained metadata after initialization
at the native provider and manifest adapter boundary.
Profile 62 registration requires qualification of those integrated paths.
The candidate's single lazy manifest owns finite record and descriptor tables.
The warm-path audit found no permanently retained lookup storage beyond those tables
and the finite predecessor inventories.
A native diagnostic on the candidate and the isolated P249S105 variant corroborated
the audit over two 1,024-query windows.
It observed address growth in the leaked-copy variant.
The provider requirement allows bounded implementations with different reference addresses.
[Provider contract](../nodes/intrinsic-metadata-provider.md) ·
[Integrated qualification](../registries/proxy-guest-qualification.md#warm-intrinsic-metadata-lookups)

The stand-alone v29 leaf remains qualified for its declared metadata contract.
Its historical P249S105 verdict remains unpromised because QUERY-1 places no retained-storage
bound on that interface.
