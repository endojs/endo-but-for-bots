---
id: array-compatibility-frontier
kind: hole
about: [INTRINSIC-LIBRARY-1, TEST262-SELECT-1, ARRCB-SPECIES-1, ARRCB-VISIT-1, ARRRED-ENTRY-1, ARRRED-VISIT-1]
found-by: spec-author
class: clarification
status: open
blocks: false
---

# Array compatibility after the callback and reduction slices

The native profile 49 candidate covers the methods in the
[Array callback contract](../nodes/array-callback-methods.md).
The native profile 53 candidate adds [reduce and reduceRight](../registries/script-array-reduction.md)
for the admitted Array-like receivers, including implicit seed search in both directions.
The release inventory retains these independently observable prerequisites.

- Implement BigInt boxing and the canonical BigInt.prototype graph. The
  existing host VM admits primitive BigInts but cannot ToObject one for an
  Array method. Borrowing with BigInt must eventually produce the genuine
  boxed primitive, including its prototype, [[BigIntData]] and valueOf behavior,
  even if no callback is invoked. Do not use a surrogate ordinary wrapper.
- Admit Proxy and revocation. Recheck Array.IsArray recursive branding,
  constructor realm normalization for callable/revoked Proxy,
  HasProperty/Get trap order and invariants, and defineProperty on species
  results. Maintain guest exceptions and avoid trap-visible speculative work.
- Qualify cross-realm original cases against supported realm creation.
  Within the shared-isolate locked manifest, compartment identity and
  constructor execution are covered explicitly. A future facility admitting
  distinct intrinsic graphs requires exact ES normalization for the foreign
  intrinsic Array, alongside all existing reference validation.
- The Array species helper is a prerequisite for concat, slice, splice,
  flat and flatMap. Those require their own algorithms, including spreadability,
  index shifting, flattening and limits, plus the join and string-conversion
  obligations. The TypedArray library has its own validation, species,
  detachment, resize, and result semantics.
- find, findIndex, findLast and findLastIndex must Get through holes and use the corresponding
  direction. includes and indexOf/lastIndexOf use different equality and
  hole handling. Every remaining static method, mutator, copying method,
  iterator alias and unscopables entry is tracked by the
  [release inventory](../registries/intrinsic-release.md).
