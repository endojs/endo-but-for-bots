---
id: intrinsic-manifest-v20
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-STRCCA
depends: [intrinsic-manifest-v19]
sources: [upstream:ecma262-string-char-code-at, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v20

## Contract

The native profile 48 tuple selects `locked-realm-bootstrap-v20`.
Lift all 211 identities from v19 and add one identity, `String.prototype.charCodeAt`.
Preserve v19 for every prior tuple selecting it.

## Requirements

- **INTRINSIC-STRCCA-ID-1** Keep exact UTF-8 canonical names in byte order.
  Lift prototypes, both optional accessor slots, object-valued descriptors
  and static global values to v20 identities. Preserve roles, scalar slots,
  extensibility and descriptors subject to the single addition below.
  Keep the same 30 initial global recipes, protected-name predicate and
  13 well-known symbols. Reserve identities before resolving links and publish
  only the complete graph.
- **INTRINSIC-STRCCA-SHAPE-1** The new object is native callable, nonconstructible
  and nonextensible, with Function.prototype as prototype and no scalar slot.
  Its complete ordered own properties are `length` (Number bits
  `0x3ff0_0000_0000_0000`) and `name` (String `charCodeAt`), both data properties
  with writable, enumerable and configurable all false.
  Define the method on String.prototype as a data property whose value is the
  shared new identity, with all three attributes false. Complete String.prototype
  own key order is length, constructor, charCodeAt, slice, toString, valueOf,
  Symbol.iterator. Retained keys keep their previous relative order.
- **INTRINSIC-STRCCA-API-1** Use safe Rust leaf `pigiron-intrinsic-manifest-v20`
  depending on v19. Mirror its public API, replacing the lift/projection pair
  with `Id::from_v19` and `Id::as_v19` and retaining Dispatch, Key, ScalarSlot,
  SymbolId, symbol and symbols as re-exports. The lift is injective. Projection
  inverts the lift and returns None for the new identity alone. Canonical lookup
  is exact and retains all existing IDs by name. Own string and symbol lookups
  keep the v19 own-only exact matching rules, including ill-formed UTF-16 misses.
  Ordinals, addresses and hashes carry no wire meaning.

## Vectors

Compare all retained records by canonical name against independently enumerated
v19 records, including both accessor slots, scalar slots and ordered graph edges.
Verify the full addition and own-key order through native reflection.
Check both initial compartment entry paths, same-isolate identity, no construction,
exact-name lookup and rejected prefix, suffix, case, NUL and predecessor lookups.
Confirm 212 byte-sorted IDs and the exact zero-based span 172 through 179:
`String`, `String.fromCharCode`, `String.prototype`, `String.prototype.charCodeAt`,
`String.prototype.slice`, `String.prototype.toString`, `String.prototype.valueOf`,
`String.prototype[@@iterator]`.
Check UTF-16 own lookup for `charCodeAt` on the owner and misses on other owners,
including case, BOM, trailing NUL and lone surrogate variants.
Compare the 30 global recipes and all 13 symbols to v19 and exercise the protected
predicate on `String`, `charCodeAt`, BOM, NUL, case and ill-formed UTF-16 inputs.
Validate exact named reference bytes and ordinary admission for retained forms.
Reject a missing name, a wrong selector, invalid UTF-8, and trailing NUL.

## Qualification

Generate standalone Cargo checks from the contract with v19 as the independently
enumerated predecessor oracle. Check the exact new row with literals sourced from
the contract. Hold out adversarial checks for canonical lookups, inherited edges
and descriptors, projection and own query boundaries from implementation generation.
Record the compiler and input hashes, run the checks against the exact manifest,
and run mutation checks covering misadmission, lost lifts, and descriptor metadata
and order. Lock the standalone manifest through SpecGraph after qualification.
Native VM integration, restart and original corpus checks are a separate gate.

## Decisions

[Native successor and locked graph](../decisions/string-char-code-at-admission.md).

## Open questions

Native generation and qualification are pending.
