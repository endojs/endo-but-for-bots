---
id: intrinsic-manifest-v10
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V10
depends: [intrinsic-manifest-v9]
---

# Locked intrinsic manifest v10

## Contract

The Boxed Scalars Script profile selects `locked-realm-bootstrap-v10`.
Lift the complete v9 graph bijectively. Preserve its prototype, property, global,
symbol and dispatch metadata. Use the [compatibility decision] for insertion
order, object lookup and protected globals.

| Object | Prototype | Call | Construct | Slot | Own string keys in order |
| --- | --- | --- | --- | --- | --- |
| Boolean | Function.prototype | Native | Native | Absent | length, name, prototype |
| Boolean.prototype | Object.prototype | Absent | Absent | BooleanData(false) | constructor, toString, valueOf |
| Number | Function.prototype | Native | Native | Absent | length, name, EPSILON, isFinite, isInteger, isNaN, isSafeInteger, MAX_SAFE_INTEGER, MAX_VALUE, MIN_SAFE_INTEGER, MIN_VALUE, NaN, NEGATIVE_INFINITY, POSITIVE_INFINITY, prototype |
| Number.prototype | Object.prototype | Absent | Absent | NumberData(+0) | constructor, toString, valueOf |

Every new object is nonextensible and has only frozen own data descriptors,
with all flags false. No new object has own symbol keys. Constructor and
prototype edges point to the canonical matching objects. Each constructor
has length 1 and its own canonical name. Each method is a distinct
nonextensible native callable with Function.prototype as prototype and absent
construct. Its own keys are length and name in that order, referencing the
values below. The method's canonical identity is its owner followed by a dot
and the own key. Each method has an absent scalar slot.

| Owner | Method names | Length |
| --- | --- | --- |
| Boolean.prototype | toString, valueOf | 0 |
| Number.prototype | valueOf | 0 |
| Number.prototype | toString | 1 |
| Number | isFinite, isInteger, isNaN, isSafeInteger | 1 |

| Number constant | Binary64 bits (hexadecimal) |
| --- | --- |
| EPSILON | 3cb0000000000000 |
| MAX_SAFE_INTEGER | 433fffffffffffff |
| MAX_VALUE | 7fefffffffffffff |
| MIN_SAFE_INTEGER | c33fffffffffffff |
| MIN_VALUE | 0000000000000001 |
| NaN | 7ff8000000000000 |
| NEGATIVE_INFINITY | fff0000000000000 |
| POSITIVE_INFINITY | 7ff0000000000000 |

## Rust contract

Use the [v9 Rust interface](intrinsic-manifest-v9.md#rust-contract) with the
following deltas. Use the same types and query semantics as v9, versioning
types that carry Id. Keep Dispatch, Key and SymbolId shared. Replace the
bridge methods with `from_v9` and `as_v9` of identical direction and behavior.
Set PROFILE to `locked-realm-bootstrap-v10`. Scalar slots are intrinsic
metadata independent of the own-descriptor data model.

```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarSlot {
    BooleanData(bool),
    NumberData(u64),
}

pub fn scalar_slot(id: Id) -> Option<ScalarSlot>;
```

## Requirements

- **INTRINSIC-V10-ID-1** Expose the exact byte-sorted merge of v9 with these
  twelve identities, exact-name lookup and the v9 bridge.
- **INTRINSIC-V10-SHAPE-1** Expose the specified complete own surface, scalar
  slots, prototype edges, frozen flags, and call and construct descriptors.
  Query own descriptors by exact UTF-16 and symbol identity.
- **INTRINSIC-V10-GLOBALS-1** Lift the predecessor recipes and protected names,
  adding the exact canonical Boolean and Number recipes. Preserve object and
  symbol graph closure without access to guest heap or host services.

## Vectors

- **INTRINSIC-V10-ID-1** Compare the merged enumeration and every round trip.
  Test case, prefix, BOM, non-ASCII and trailing-NUL near-misses.
- **INTRINSIC-V10-SHAPE-1** Compare complete descriptors and key order. Resolve
  all prototype and value edges. Test that the two canonical prototypes have
  scalar slots and all other native identities return None. Check unadmitted
  formatting and parser aliases, inherited keys and symbol queries return None.
- **INTRINSIC-V10-GLOBALS-1** Compare all lifted recipes, flags and symbol
  identities. Test exact protected-name lookup and canonical constructor
  aliases. Query the metadata in native and Wasm without clock or entropy.

## Integration boundary

The [boxed scalar registry](../registries/script-boxed-scalars.md) supplies
profile selection, native dispatch and persistence.

## Decisions

- [Boxed scalar manifest compatibility][compatibility decision]

## Open questions

None.

[compatibility decision]: ../decisions/boxed-scalars-manifest-compatibility.md
