---
id: weak-native67-admission
kind: decision
status: needs-owner
affects: [INTRINSIC-WEAK-IDS-1, INTRINSIC-WEAK-LIFT-1, INTRINSIC-WEAK-SHAPE-1, INTRINSIC-WEAK-GLOBALS-1, WEAK67-TUPLE-1, WEAK67-REALM-1, WEAK67-SWEEP-1]
sources: [upstream:ecma262-weakmap, upstream:ecma262-weakset, upstream:ecma262-weak-key, upstream:hardenedjs]
---

# Weak collections use an explicit native base profile 67

## Decision

Reserve native base profile 67, Script goal 1, wire version 2 with zero mask,
checkpoint format 67, work schedule pigiron-script-work-67 and manifest v33.
Provision only explicitly on an empty native lineage. Adopt the existing
canonical identity bridge, locked descriptor policy and exact protected
global lookup. Append WeakMap and WeakSet in that order, with prototype
constructor first, named methods in clause order, then Symbol.toStringTag.
The pinned WeakMap and WeakSet clauses describe the matching constructor
and prototype links and method inventories. The locked graph makes those
descriptors immutable in each compartment. Candidate native execution
supplies no maintenance authority.

Reason: previously issued artifacts and grants keep their visible bindings
and work schedules. Isolate-local admissions can measure the proposed
point and fuel costs without altering existing tuples.

## Alternatives

- Extend profile 66 in place. Previously issued artifacts gain observable
  protected globals and stored native references, changing prior semantics.
- Use host or engine-specific prototype property creation order. The same
  candidate tuple then exposes different reflection order across engines.
- Sweep when native execution is admitted. Unclassified roles and missing
  conditional-edge proofs can make reachable data eligible for deletion.
