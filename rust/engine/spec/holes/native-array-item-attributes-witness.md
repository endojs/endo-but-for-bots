---
id: native-array-item-attributes-witness
kind: hole
about: [IH-ARR-ATTR-1]
found-by: spec-author
class: check-gap
status: open
---

# Independent native Array item attribute witness

The inherited failure reproduces at `563fa768c`.
A strict indexed write from an uncaptured local const creates a nonwritable own
Array item, and subsequent strict overwrite and sort writeback throw TypeError.
The [S1 diagnostic](../../targets/native/evidence/m3/README.md#inherited-array-assignment-failure) records the
inherited observation separately from the sort price evidence.

Freeze the [contract and vectors](../nodes/native-array-item-attributes.md) and
harness interface, then obtain independent checks using the
[retained-code qualification process](../decisions/retained-code-qualification.md).
Record the pre-fix transcript and revision and the candidate fingerprint.
Demonstrate sensitivity to propagating the source flag on creation and dropping
destination attributes on overwrite.
The const-created vectors should fail the first adverse check, and the sealed
replacement should fail the second.
Record exact named integrated cases and adverse results and adjudicate them before
closing the gap.
