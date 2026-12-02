---
id: script-indexed-descriptors
kind: registry
target: rust
depends: [script-bindings-and-operators]
affects: [LANG-ARRAY-1, LANG-BINARY-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, BROWSER-PARITY-1]
---

# Array length and Uint8Array indexed definitions

In checkpoint format 5, definitions of Array length follow
[ArraySetLength](https://tc39.es/ecma262/#sec-arraysetlength).
A supplied value undergoes ToUint32 and then ToNumber, including separate
observable conversions for an object.
A mismatch raises RangeError before checking the descriptor against the current
length attributes.
Absent descriptor fields preserve their current values.
An assignment to writable Array length uses the same operation with just a value.
An assignment to nonwritable Array length fails before converting the value.

A shrink visits existing own array indices at or above the requested length in
descending order.
If deletion fails, length becomes one more than that index and the operation
raises TypeError.
Higher indices already deleted stay deleted when the guest catches the error.
If requested, length becomes nonwritable on either outcome of the deletion loop.
No element getters are invoked and inherited properties are unaffected.
The implementation may stage the final length after deletions because this loop
cannot invoke guest code.
Reuse the indexed own-property records and existing length metadata.
Use the same own-key scan quota and charge as own-key reflection for a shrink,
with one additional credit per attempted deletion.
The work depends on the stored own keys and attempted deletions, independently
of the numeric length of the holes.
A host interruption follows the enclosing execution savepoint rules and rolls
back the deletion and length changes together.

Definitions on canonical numeric Uint8Array keys follow
[TypedArray DefineOwnProperty](https://tc39.es/ecma262/#sec-typedarray-defineownproperty).
Reject an invalid integer index, an accessor descriptor, or an explicitly false
configurable, enumerable, or writable field before converting the descriptor's
value.
When a value is supplied, perform the normal numeric conversion and write the
Uint8 byte to the view's shared buffer.
Absent values do not change the byte.
These operations retain their ordinary call, descriptor field and value
conversion charges.
Canonical numeric keys never create records in the ordinary property table.
The virtual indices are the only canonical numeric keys in reflected own keys,
including when reading checkpoints with previously written ordinary shadow
records.
