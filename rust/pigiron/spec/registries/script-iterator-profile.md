---
id: script-iterator-profile
kind: registry
target: rust
depends: [script-iterators, script-wire, checkpoint-store, fuel, intrinsic-manifest]
affects: [LANG-PROFILE-1, AOT-VERIFY-1, AOT-RESTART-1, METER-SCHEDULE-1, HEAP-RECORDS-1, INTRINSIC-ID-1, INTRINSIC-SHAPE-1, BROWSER-PARITY-1]
---

# Iterator development profile

| Script profile | Artifact ABI | Required features | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- |
| Bindings | 5 | 31 | 5 | `pigiron-script-work-5` | `locked-realm-bootstrap-v1` |
| Iterators | 6 | 63 | 6 | `pigiron-script-work-6` | `locked-realm-bootstrap-v2` |

Profile 6 requires feature bit 5 along with the five preceding feature bits.
The artifact inherits the profile 5 opcodes, operands and verifier rules.
The [strict synchronous for-of increment](script-for-of.md) adds profile 6 opcodes and
verified continuation slots without changing existing artifact or checkpoint encodings.
The ABI still distinguishes code and grants for the profiles because realm behavior differs.
Profile 6 is an explicit development opt-in and is subject to the iterator integration and
acceptance requirements in [Synchronous iterators](script-iterators.md).

A fresh store group may select format 6 at an administrative safe point.
An existing checkpoint cannot switch formats.
The selected format determines artifact verification, execution, continuation decoding,
manifest lookup and canonical intrinsic and symbol admission.
Profiles 1 through 4 retain their prior native selectors and value contracts.
Format 5 continues to reject canonical names outside the v1 manifest.
Format 6 resolves canonical names against v2, including those that also appear in v1.
Shared canonical names retain their spelling and value encoding.
Host and guest compartments use the selected profile's descriptors, protected binding names,
and global recipes.

Memory, SQLite and the Wasm browser store accept format 6 with the same revision and
frontier checks used by preceding profiles.
Logical transfer requires a uniform history format and verified artifacts whose exact profile
and identity match their checkpoint and keys.
Heap points remain subject to that format's record admission on read.
A mismatch fails through the storage or artifact error channel.

Schedule 6 inherits the charges of schedule 5 for existing operations.
Guest compartment provisioning charges one unit per installed global descriptor using the
selected manifest's descriptor count, in addition to the unchanged compartment charges.
Iterator work is governed by the debit points specified in [Synchronous iterators](script-iterators.md).
The [fixed binary view registry](script-binary-views.md) defines ArrayBuffer construction
and its Uint8Array aliasing overload under this profile.

The [Indexed Map development profile](script-map-profile.md) specifies a separate successor tuple.
