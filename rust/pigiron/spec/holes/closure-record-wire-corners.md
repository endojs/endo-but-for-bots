---
id: closure-record-wire-corners
kind: hole
about: [CLOSURE-RECORD-HEADER-1, CLOSURE-RECORD-SCOPES-1, CLOSURE-RECORD-BOUNDS-1]
class: check-gap
found-by: adversary-checks
status: resolved
applied: [closure-record]
evidence: [spec/holes/evidence/closure-record/before-port.json, gen/closure-record/check/adv-wire-corners.rs, gen/closure-record/check/adv-wide-scope-bound.rs, gen/closure-record/mutation.json]
---

# Low IDs, high-bit captures and wide scope counts

Nine [mutations](evidence/closure-record/before-port.json) changed valid header bytes,
capture order or the rejection of an oversized capture list while passing the blind checks.
The independent wire witness includes a zero digest and low header IDs, a high-bit scope
and the order of two distinct scope IDs.
The wide-count witness supplies 65,536 valid nonzero scopes to the encoder.

## Resolution

Three [ported checks](../../gen/closure-record/check/) rejected all nine wire changes.
The two wire-corner tests killed S04, S09, S14, S15, S47 and S49 for header values and
S48 and S50 for capture IDs. The wide-count test killed S32.
The full native replay killed 39 mutations, with eight equivalent alternatives and three
ordering faults covered by the [validation-order audit](closure-record-validation-order.md).
