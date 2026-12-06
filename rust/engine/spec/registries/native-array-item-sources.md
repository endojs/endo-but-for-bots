---
id: native-array-item-sources
kind: registry
target: rust
depends: [native-array-item-attributes, native-delivery]
affects: [IH-ARR-ATTR-1, IH-ARR-SOURCE-1, IH-DLV-WORK-1]
---

# Native Array item creation and consumption vectors

## Fresh items from push

Apply the [ordinary Array item attributes](../nodes/native-array-item-attributes.md) to fresh
own data properties created by `Array.prototype.push` on an ordinary Array.
The argument supplies the value, and each new property is writable, enumerable and configurable.
In strict Script run `const x=3;const a=[];a.push(x);a.push(2,3)` with `x` uncaptured.
Require the pushes to return 1 and 3, the items to be `[3, 2, 3]` with ordinary attributes,
and a strict overwrite of index 0 to succeed without changing `x`.
Keep the existing push frame, growth and per-item charges and ordinary `[[Set]]` constraints.

## Array values consumed by Uint8Array

With the intrinsic Array iterator, `new Uint8Array(array)` consumes the indexed values in order,
including data properties stored under named index keys.
Collect those values before coercing any element.
Run the following strict Script independently of the const-argument vector.
It uses an explicit descriptor and only literal push arguments.

```js
const a=[1,2,3];Object.defineProperty(a,'0',{writable:false});a.push(4);a.push(5);new Uint8Array(a)
```

The original engine returned `1,2,3,0,0`.
Require length 5 and `1,2,3,4,5`, with index 0 of the source still nonwritable.

Use an own indexed getter that appends an item and records its call, followed by an item whose
`valueOf` records its call and changes that appended value.
Require one getter call before coercion, inclusion of the appended item, and the value read
before coercion.
Use an inherited indexed getter in a separate control to verify that a hole can resolve through
the prototype.
Observable indexed reads must follow the iterator semantics, including length changes during
iteration.

For ordinary sparse Arrays with no observable indexed reads, retain the length check and backing
charge before collection, with scratch proportional to present entries.
Keep the in-bounds sparse hole and overlong-source refusal controls in
[`typed_array_source_length.rs`](../../ironhorse-vm/tests/typed_array_source_length.rs).
Preserve the existing charges on admitted packed and ordinary sparse paths.
Account for observable iteration using the existing work allowance.

For a sparse source with an ordinary prototype, also check passive data at a hole.
Use the same conversion script and length for an absent value and an inherited one.
A 1,024-element source keeps the fixture small while distinguishing a packed backing
charge from allocating an iterator result object on every read.
Publish setup separately so only conversion and fixed-size output enter the comparison.
The inherited data must reach the destination within the ordinary sparse conversion budget.
Check precedence among the receiver, a nearer ordinary object and a farther Array.
An own item that shadows an inherited getter must leave that getter uncalled.
