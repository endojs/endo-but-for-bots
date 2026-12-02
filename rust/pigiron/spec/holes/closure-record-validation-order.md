---
id: closure-record-validation-order
kind: hole
about: [CLOSURE-RECORD-BOUNDS-1]
class: check-gap
found-by: adversary-checks
status: resolved
applied: [closure-record]
evidence: [spec/holes/evidence/closure-record/instrument-order.py, spec/holes/evidence/closure-record/order-mutation.json]
---

# Reject malformed shapes before work

The encoder must reject excess scope counts before reserving output space.
The decoder must reject malformed lengths before reading a field or allocating storage.
Three [mutations](evidence/closure-record/semantic-mutants.json) changed this order and
returned the same rejection to the caller.

## Resolution

Independent source review confirmed that both decode length checks precede all field reads
and reservations. Encoding checks the scope count before it reserves output space.
Mutant S39 reserves output for 257 scopes, S40 reserves scope storage for a 61-byte
record and S41 reads header fields from that record.
The [native witness](evidence/closure-record/instrumented-order.rs) records allocation
and header-read events at those sites.
Run `python3 rust/pigiron/spec/holes/evidence/closure-record/instrument-order.py` from
the checkout to compile a private copy with Rust 1.91.1 and replay all three faults.
Both baseline tests passed. All three reordered copies failed the expected check.
The standard public-API mutation report retains these three gaps because its observers
cannot see the internal operations. Repeat the source review when the codec changes.
