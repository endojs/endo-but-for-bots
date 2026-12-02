---
id: promise-method-manifest-compatibility
kind: decision
status: decided
affects: [INTRINSIC-V5-ID-1, INTRINSIC-V5-SHAPE-1, INTRINSIC-V5-CLOSED-1, INTRINSIC-V5-HOST-1, INTRINSIC-V5-GLOBALS-1, LANG-PROFILE-1, HEAP-RECORDS-1, METER-SCHEDULE-1]
sources:
  - upstream:ecma262
  - upstream:ecma262-integrity
---

# Promise method manifest compatibility

## Decision

Use a distinct v5 view selected by the Promise Methods profile.
Bridge the shared v4 canonical identities, global recipes and symbols.
Publish catch and finally as frozen methods with separate identities on the existing
Promise prototype. Profile 10, checkpoint format 10 and work schedule 10 select
the new view, callback capture records and generic capability encoding together.
Open each predecessor with its original selectors and manifest through its
existing compatibility checks.
ECMA-262 specifies the Promise prototype properties without prescribing
a creation sequence for the initial string keys. The v5 table uses the
Promise prototype clause order as its canonical string key order. The
predecessor keys retain their descriptors and relative order.

## Alternatives

- Modify the v4 graph in place. Existing artifacts would observe new Promise
  prototype keys and could begin running new callbacks under an old fuel budget.
- Extend only the manifest version. Saved wrapper identities and generic capability
  records would lack an unambiguous compatible checkpoint and artifact profile.
