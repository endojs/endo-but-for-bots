---
id: native-array-item-attributes
kind: behaviour
target: rust
prefix: IH-ARR
depends: []
---

# Preserve ordinary Array item attributes

## Contract

A strict Script grows or updates an ordinary Array and inspects its own data properties.
The attributes belong to the destination.
Construction of a Uint8Array from that Array observes the input sequence.

## Requirements

- **IH-ARR-ATTR-1** — When ordinary indexed assignment creates an own data property on
  an ordinary Array with the standard prototype, give it writable, enumerable and
  configurable attributes regardless of the binding that supplied the value.
  A successful replacement preserves the destination attributes.
  A strict write to a nonwritable item throws TypeError, even with its current value.
  Assignment to a const binding continues to throw TypeError.
  Apply the same rules to indexed writeback by `Array.prototype.sort`.
- **IH-ARR-SOURCE-1** — A successful ordinary push creates writable, enumerable,
  configurable own data properties for new indices.
  With intrinsic Array iteration, Uint8Array construction observes all indexed values
  in order, including named properties and inherited elements at holes.
  Read the sequence before converting its values, honoring getters and changes in length.
  Preserve sparse source admission and the charging of ordinary packed inputs.

These rules follow ECMAScript's OrdinarySetWithOwnDescriptor, Array [[DefineOwnProperty]],
SetIntegrityLevel and Array.prototype.sort.
Keep the existing length, inherited setter, mapped arguments, explicit descriptor,
integrity and growth charging behavior.

## Vectors

Use independent receivers for the operations below.
Inside the seed script, assign directly from an uncaptured local `const rhs = "b"`.
Use a different const binding for the strict reassignment control and verify that its
value remains unchanged after TypeError.
Catch expected exceptions and record their classes.
Record Array lengths, values and descriptors, distinguishing an absent index from a
property with all three flags false.
The descriptor tuples below list value, writable, enumerable and configurable.

| Receiver and operation | Before | Outcome and after |
| --- | --- | --- |
| Extend `[]` densely with `a[0] = rhs`, then assign `a[0] = "c"` | Length 1, `["b", true, true, true]` | Write succeeds, length 1, `["c", true, true, true]` |
| Fill index 0 of `new Array(1)` with `rhs`, then delete it | Length 1, `["b", true, true, true]` | Delete returns true, length 1, index 0 absent |
| Create `[rhs, "a"]` by indexed assignment to an empty Array, then sort | Length 2, values `["b", "a"]`, ordinary attributes at both indices | Sort succeeds, length 2, values `["a", "b"]`, ordinary attributes at both indices |
| Create `["b", "a"]` as a literal, then sort | Length 2, values `["b", "a"]`, ordinary attributes at both indices | Same result as the indexed-assignment sort |
| Set index 0 of `["b", "a"]` with `Object.defineProperty` to writable false, enumerable and configurable true, then assign `"b"` at index 0 and sort | Length 2, `["b", false, true, true]` at index 0 | Both operations throw TypeError, length 2, values `["b", "a"]`, same descriptor at index 0 |
| Seal a length-1 Array whose index 0 was assigned `rhs`, then assign `"c"` at index 0 and delete it | Length 1, `["b", true, true, false]` | Write succeeds, delete throws TypeError, length 1, `["c", true, true, false]` |
| Freeze a length-1 Array whose index 0 was assigned `rhs`, then assign `"c"` at index 0 and delete it | Length 1, `["b", false, true, false]` | Both operations throw TypeError, length 1, same descriptor |

### Delivery and restart

Use the same three verified Script entries with ample budget on Memory and SQLite,
under both ordinary M3 and the opt-in [S1 catalog](../registries/native-sort-s1.md).
The seed retains the independent Arrays on the compartment global, reports their initial
descriptors and publishes before any overwrite, sort or delete.
Close the SQLite writer and reopen the committed head under the same catalog.
The second entry reads the pre-operation state, runs the operations and reports their
outcomes and resulting state before publishing.
Close and reopen SQLite again, then read the final state in a third entry.
Compare ordered observations across all four runs and receipts across backends within
each catalog.
The [delivery identity](native-delivery.md) and [publication](native-publication.md)
contracts govern the harness.
The attribute contract applies independently of the S1 price oracle.

Use fresh seeds to establish creation and persistence of the specified attributes.
Keep the existing readers for pre-fix state.
A persisted false writable bit can represent an intentional descriptor.
Any repair of existing items or change to replay admission requires its own compatibility
decision and evidence.


The separate [source vectors](../registries/native-array-item-sources.md) cover push,
construction, observable reads and sparse source admission.

## Decisions

- [Retained-code qualification](../decisions/retained-code-qualification.md)

## Open questions

The [witness gap](../holes/native-array-item-attributes-witness.md) tracks independent
review and adverse evidence for both requirements.
