---
id: math-manifest-compatibility
kind: decision
status: convention
affects: [INTRINSIC-V7-ID-1, INTRINSIC-V7-SHAPE-1, INTRINSIC-V7-GRAPH-1, INTRINSIC-V7-GLOBALS-1, INTRINSIC-V7-HOST-1]
sources: [upstream:ecma262, upstream:hardenedjs]
---

# Exact Math manifest compatibility

## Decision

Use the existing immutable versioned bridge to add Math and its exact methods.
The new Math global is inserted in clause-name order between Map and Object.
Within Math, use the ECMAScript edition's clause order for constants and
methods, with the symbol last in internal own-key order.
All predecessor relative orders, identities and protected names remain stable.
Store the eight Number constants as bits and reuse native name references for
all new objects. Native metadata remains independent of the guest heap and host
numeric services. The existing Realm policy governs the locked descriptors and
omission of Math.random.

## Alternatives

- Change the predecessor manifest in place, making new Math references or
  protected names observable in existing histories.
- Give Math a separate heap allocation in each compartment, requiring
  redundant metadata points and giving equivalent recipes different
  identities in the shared locked Realm.
