---
id: regexp-manifest-v18
kind: decision
target: rust
status: convention
affects:
  - INTRINSIC-V18-ID-1
  - INTRINSIC-V18-SHAPE-1
  - INTRINSIC-V18-GLOBALS-1
  - INTRINSIC-V18-REALM-1
  - REPROFILE-REALM-1
sources:
  - upstream:ecma262-regexp-construction
  - upstream:ecma262-regexp-execution
  - upstream:ecma262-regexp-protocols
  - upstream:ecma262-integrity
  - upstream:hardenedjs
---

# RegExp manifest compatibility

## Decision

Use the immutable versioned bridge for the 16 RegExp identities selected by the
[profile 43 registry](../registries/script-regexp.md).
Keep the engine's canonical-name representation and its current optional accessor
identity fields.
The ten prototype getters and the constructor species getter are callable objects
admitted through the same lookup and reference paths as earlier accessor functions.
Accessor descriptors store links to them and an absent setter.
Guest reflection reports those links, and ordinary Get dispatches with the original
receiver.
Follow the [native realm policy](realm-capabilities.md) for locked properties,
constructor/prototype cycles, shared identity and hardened wrappers.

Append the `RegExp` global recipe to the lifted v17 list, as specified by the profile.
Earlier revisions used interior positions for their own additions, including the Boolean
and Number recipes in v10.
The global recipe order is a per-revision observable contract, while canonical object
enumeration has a separate byte-sort rule.
Use the exact added UTF-16 name in the v18 protected set and preserve all v17 names.
Both global installation and endowment checks select this view through the profile.

Use the ECMAScript constructor and prototype clause order for the admitted properties
with native function metadata first.
The pinned clauses define the ordinary unbranded prototype and its inherited
`valueOf`; they also separate static species from the deferred RegExp protocol methods.
The existing symbol registry suffices for species, IsRegExp and the inherited
toStringTag override.
All additions use exact canonical names, including the established
`get [@@species]` identity syntax and the separate guest function name.
The [standalone manifest](../nodes/intrinsic-manifest-v18.md) owns the exact graph
and independent metadata vectors.

## Alternatives

Changing v17 would make profile 42 acquire a new initial binding, alter its protection
set and admit new native values at reopen.
Per-compartment copies would alter shared identity and require allocated metadata.
Adding a separate getter-value kind or a compact RegExp selector would duplicate existing
reference and descriptor representations.
