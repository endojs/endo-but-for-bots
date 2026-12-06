---
id: native-delivery-accounting-witness
kind: hole
about: [native-delivery-accounting, IH-DLV-WORK-1, IH-DLV-IDENTITY-1]
found-by: spec-author
class: check-gap
status: open
evidence: [spec/registries/native-delivery-vectors.md, spec/registries/native-reaction-work.md, spec/registries/native-typed-sort-work.md, spec/registries/native-array-sparse-source-work.md]
---

# Independent charges and admission checks are missing

Freeze the effective trial profile, include all charge reversals and bound unchecked work.
Derive the raw debit at each interruption point independently.
Check profile substitution, cold and warm execution, in-memory and SQLite resume, exact
and one-short results, overflow and distinct quota failures.

The [single-reaction worksheet](../../targets/native/fixtures/native-reaction-work/worksheet.md)
gives independent absolute prices for a throw followed by one fulfilled Promise reaction.
Extend that derivation to Q1's nested jobs, suspended await and later settlement.
The [TypedArray sort](../registries/native-typed-sort-work.md) and
[sparse Array conversion](../registries/native-array-sparse-source-work.md) measurements
identify native loops that still require prices and interruption bounds.
