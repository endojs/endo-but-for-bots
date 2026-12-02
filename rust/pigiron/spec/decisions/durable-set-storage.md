---
id: durable-set-storage
kind: decision
status: convention
affects: [SET-KEY-1, SET-INDEX-1, SET-WRITE-1, SET-ITERATION-1, SET-STATE-1, INTRINSIC-V11-ID-1, INTRINSIC-V11-SHAPE-1, INTRINSIC-V11-GLOBALS-1]
sources: [upstream:ecma262-set, upstream:hardenedjs]
---

# Durable Set storage and manifest

## Decision

Give Set and Set Iterator separate heap brands and record families.
Share the Map key codec and ordinal search contract. The member record
carries only the ordinal. The order record carries the element once and
supplies either iterator kind and forEach. Retire a complete generation
by writing wrapper metadata on clear. Keep the next ordinal monotonic so
that an outstanding persisted cursor can resume in the current generation.

Keep the inherited [cold lookup decision](cold-map-lookup.md) and
[locked override decision](prototype-overrides.md). The manifest exposes
a frozen canonical Set and installs its species accessor using the same
canonical name form as Promise's species accessor.
The keys and Symbol.iterator properties name the values identity.
Use ECMAScript clause order for Set.prototype and SetIteratorPrototype,
following the existing Map manifest convention. This is PigIron's deterministic
bootstrap order. The upstream Set clauses specify descriptors and aliases.
For example, Node 22's V8 places has before add and the tag before Symbol.iterator
on Set.prototype. Use the exact manifest order in PigIron checks.

## Alternatives

A Map with a dummy payload could share an entry layout, but its payload
adds no Set state and its brand must remain separate. A dense array or
process-local membership cache requires materializing members or scanning
retired positions on cold access. Keeping a monotonic generation and a
bounded successor path avoids that work.
