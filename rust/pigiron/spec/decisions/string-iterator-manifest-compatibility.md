---
id: string-iterator-manifest-compatibility
kind: decision
status: decided
affects: [INTRINSIC-V4-ID-1, INTRINSIC-V4-SHAPE-1, INTRINSIC-V4-CLOSED-1, INTRINSIC-V4-GLOBALS-1, INTRINSIC-V4-HOST-1]
sources:
  - upstream:ecma262
  - upstream:ecma262-integrity
---

# String iterator manifest compatibility

## Decision

Select a distinct v4 view through the String iterator development profile.
Place the standard factory on String.prototype and the branded next method
on its own StringIteratorPrototype, linked to the shared Iterator prototype.
Keep v3 available under its existing selectors and bridge its canonical
identities into v4. Use the v3 global recipes, symbol identities and protected
names in v4.
The consumer can instantiate this metadata with the existing browser host imports.
Initializing a shared table has no need for host entropy.

## Alternatives

- Extend the existing manifest in place. Existing artifacts could observe a new
  property and iterate a source that previously threw on iterator acquisition.
- Special-case String at consumer entry points. Direct calls and overrides would
  have a different observable contract from iteration in for-of, binding
  patterns or Promise.all.
