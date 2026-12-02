---
id: synchronous-generator-profile
kind: decision
target: rust
status: decided
affects: [LANG-PROFILE-1, AOT-FORMAT-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-EXECUTION-1, INTRINSIC-V13-ID-1, INTRINSIC-V13-SHAPE-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1]
---

# Synchronous generator profile choices

## Decision

Select profile 28 and manifest v13 after AggregateError, as registered in the
[Synchronous Generators registry](../registries/script-generators.md).
Use function flag 0x0400, opcodes 0x6b through 0x6d, and object header tag 0x1a.
Keep inherited closure authority and call semantics.
Give each actual generator one ordinary object identity and use it to own its
activation records throughout its lifetime.
Publish only suspended or completed states.
Use existing serializable frame roles with private delegate state and a distinct
generator literal owner encoding.
Debit frame dispatch and per-slot work independently of cache state.
Expose exactly the six new locked intrinsic identities in v13, with one distinct
inert generator constructor and the existing name-backed reference format.
Use the initialization order published in the v13 table for own-key enumeration.
For example, the shared GeneratorFunction prototype installs its constructor before
its prototype property. Node 22.23.4 installs these two string keys in the opposite
order. Both yield the same constructor and prototype links.

## Alternatives

Using async continuation ownership would bind a generator to a Promise, queue or
reaction and introduce an unrelated execution root. Generator methods resume
synchronously and the object is the sole resume capability.
Storing a separate opaque frame blob would require a second geometry, bound and
validation policy for the existing protected and expression slots.
Re-running the body or formal prologue from entry would repeat guest effects and
would fail to preserve original binding cell and iterator result identity.
