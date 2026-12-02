---
id: boxed-scalars-manifest-compatibility
kind: decision
status: convention
affects: [INTRINSIC-V10-ID-1, INTRINSIC-V10-SHAPE-1, INTRINSIC-V10-GLOBALS-1]
sources: [upstream:ecma262, upstream:hardenedjs]
---

# Boxed scalar manifest compatibility

## Decision

Use the immutable versioned bridge for constructor, prototype and method
identities. Add Boolean before Compartment and Number between Math and Object,
preserving all predecessor relative global recipe orders. Use the predecessor
protected standard constructor flags (writable, enumerable and configurable all
false). The global recipes point directly at their shared constructor identities.
Use the ECMAScript 2025 clause order within new objects, preceded by each
function's length and name. Record scalar data on the two canonical prototypes
as metadata. Both ordinary wrappers and intrinsic prototypes take the
immutable brand path through the same receiver semantics.

Keep the [owner's override decision](prototype-overrides.md).
The same strict inherited-write rejection applies to the new frozen methods.
This means generic mutation tests can construct a descendant and use an explicit
own descriptor where appropriate. Official Test262 tests retain their original
operations and ordinary ECMAScript expectations.

## Alternatives

Staging either constructor in v9 would change its protected names, property
lookup and restored meaning. Allocating separate compartment copies would
change intrinsic identities and require heap metadata for common lookups.
