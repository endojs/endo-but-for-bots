---
id: set-composition-snapshot
kind: decision
status: convention
affects: [SET-INDEX-1, SET-ITERATION-1, METER-NATIVE-1, INTRINSIC-V12-ID-1, INTRINSIC-V12-SHAPE-1, INTRINSIC-V12-GLOBALS-1]
sources: [upstream:ecma262-set, upstream:ecma262-set-iteration, upstream:hardenedjs]
---

# Set composition snapshot and manifest

## Decision

Use staged logical snapshot capture where ECMAScript copies SetData.
Build inaccessible result membership and order with incremental point edits.
Preserve staged live access at each algorithm step that reads receiver SetData.
The captured view uses existing Set records and lifetime within execution.
Keep bound storage work proportional to steps and output, including when a
guest iterator throws before yielding a value. Commit the fresh result using
the existing Set record format.
For the locked realm, insert the seven frozen functions in Set clause order
and keep the established prototype override rule.

## Alternatives

Eager copying can exhaust work before a getter or iterator that fails on its
first attempt. A live receiver view at the specified copy point loses members
or adds later members under reentrancy. A host collection delegate cannot
guarantee staged durable access, guest protocol, and deterministic debits.
