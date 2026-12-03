---
id: heap-point-records
kind: registry
affects: [HEAP-IDENTITY-1, HEAP-RECORDS-1, HEAP-COLLECTION-1, MAP-KEY-1, MAP-INDEX-1, MAP-WRITE-1]
---

# First point heap record slice

All fixed-width integers are unsigned big-endian.
An object identity is a nonzero 64-bit integer scoped to a checkpoint lineage.
The allocation record stores the last assigned identity, with absence meaning zero.
Allocation stages the increment and the new object record together.
Keep these records under the same delivery rollback boundary as root and field updates.
A staged reference has no usable host authority before publication.

| Store space | Key bytes | Record bytes |
| --- | --- | --- |
| Allocation | ASCII `object` | Last allocated identity, u64 |
| Root | ASCII `heap:` followed by a host-defined UTF-8 root name | Value |
| Heap | `01` and identity | Kind and its metadata below |
| Heap | `02` and identity and a property name in UTF-16BE | Value |
| Heap | `03` and Map identity and canonical key Value | Entry ordinal u64 and Value |
| Heap | `04` and Map identity and ordinal u64 | Canonical key Value for that position |
| Heap | `05` and buffer identity and page number u32 | Nonzero 4096-byte page |

No namespace uses host address or string normalization.
Strings and property keys preserve each UTF-16 code unit, including unpaired surrogates.
Value encoding uses a one-byte tag followed by the following payload. The containing record
determines the byte length, and empty payloads require an exact one-byte encoding.

| Tag | Value | Payload |
| --- | --- | --- |
| `00` | Undefined | Empty |
| `01` | Null | Empty |
| `02` | False | Empty |
| `03` | True | Empty |
| `04` | Number | binary64 bits, u64 |
| `05` | String | UTF-16BE |
| `06` | Object reference | Identity |
| `07` | Native reference | Operation selector below |

Canonical Number records use quiet NaN bits `7ff8000000000000` for every NaN and preserve
both signs of zero. Canonical Map keys also use positive zero bits for both signs of zero.
Object key encoding reads only the identity in the reference. It does not fetch any object
record or call guest code. The full canonical bytes are the point key, so neither hashing
nor collision resolution is necessary. A missing Map entry differs from an Undefined value.
For example, key `-0` and a stored value `-0` have encodings
`040000000000000000` and `048000000000000000` respectively.

Native selectors `01` through `07` represent Map, Map.get, Map.has, Map.set, Map.delete,
Uint8Array and Uint8Array.subarray respectively. Selector `08` adds the eight-byte
endowment identity and u32 byte-output tag authorized by the host.
Selectors `09` and `0a` identify the shared Object.toString and Object.valueOf natives.

| Kind | Object | Additional metadata |
| --- | --- | --- |
| `01` | Ordinary | Empty |
| `02` | Map | Size u64 and next ordinal u64 |
| `03` | Array | Length u32 |
| `04` | Function | Empty |
| `05` | Uint8Array | Buffer identity, byte offset u32, byte length u32 |
| `06` | ArrayBuffer | Byte length u32 |

An insertion takes the next ordinal starting at zero. Its point entry, order entry and
updated metadata are staged together. A replacement reuses the ordinal and updates only
the point entry. Deletion removes the two entries and decreases size. It leaves the next
ordinal unchanged. Re-insertion takes a new ordinal. Lookup inspects the selected key and
small receiver metadata. It never reads the order entry or a referenced value object.
This slice reserves order records for the [native Map traversal contract](script-map-iteration.md).
Both point count and encoded size for these operations are independent of collection size.

Arrays in this slice support holes and stable length. Writing an index greater than or equal
to the length updates it. An explicit length assignment can grow the array.
Canonical decimal indices are in 0 through 2^32−2.
Byte views refer to an ordinary object identity for their backing buffer. Unwritten pages are
all-zero. A subarray uses the same backing identity and a checked range within its parent.
Page writes that leave the entire page zero delete its record. Reads of the entire window
are explicit operations intended for bounded byte output.
The [fixed binary view registry](script-binary-views.md) uses these same buffer and view records.
This point slice leaves the full language object descriptor, collection iteration, array length reduction, reclamation,
BigInt, Symbol, resizable buffer and detachment contracts for later implementation.

## Bindings profile additions

Profile 5 adds point representations for well-known symbols and references to the shared
intrinsic manifest. Value tag `0b` carries a symbol name. Native reference `07 11`
carries an intrinsic name. Each name is the manifest's exact UTF-8 spelling, between
one and 128 bytes. Reject unknown names, malformed encodings and unsupported profile tags.
The references can occur in ordinary data, accessor, scope, continuation and Map records
as permitted by their field types. The canonical target requires no per-vat heap record.
A manifest name for an intrinsic with a compact Native selector resolves to the
same guest identity as that selector, including when read from a property descriptor
or a saved closure. Ordinary Value writers continue to use the compact selector for
these intrinsics. An explicit intrinsic prototype uses the name-encoded form, even
when the same intrinsic has a compact selector.

All prefixes in the table are hexadecimal. Object IDs, ordinals and positions use u64
big-endian. A property suffix consists of its descriptor's key prefix and name bytes with
the object ID omitted. Preserve every code unit of a string key.

| Heap key after its prefix | Prefix | Contents |
| --- | --- | --- |
| Object ID | `07` | Explicit prototype Value under the [construction contract](script-bindings-and-operators.md) |
| Object ID, symbol name | `08` | Own descriptor keyed by the well-known symbol. Species keeps prefix `06` with no name bytes. |
| Object ID | `09` | Single byte `01` indicates nonextensibility. Absence means extensible. |
| Object ID | `0a` | Live own-key count and next insertion ordinal. Absence represents an empty index. |
| Object ID, dense slot position | `0b` | Original insertion ordinal followed by the property suffix |
| Object ID, property suffix | `0c` | Reverse mapping to the live dense slot position |
| Array ID | `0d` | Single byte `01` indicates nonwritable length. Absence means writable. |

Stage the descriptor, both directions of its index entry, and the header in the same
delivery update. Replacing a property keeps its ordinal. Deleting it can move the last
slot into its position while retaining the moved property's original ordinal.
Deleting the last property can clear the header. Re-inserting a key places it after the
surviving keys of the same class. Reflection returns array indices in ascending numeric
order, followed by other strings and then symbols in their respective creation order.
An exotic object's virtual properties participate under that object's own-key rules.
Reading a single property needs no index enumeration.
Traversing ordinary own properties of a Map wrapper reads none of its Map entries.

## Ordinary strict arguments objects

The [ordinary strict arguments registry](script-arguments-object.md#slot-points-and-transfer)
registers the profile 36 object metadata byte `1d`. Its descriptors and references use
the ordinary point formats above.

## Proxy and revoker headers

The [Proxy record layout](../decisions/proxy-record-layout.md) reserves object
metadata tags `23` and `24` under the Heap `01` key family.
Only explicitly admitting successor tuples use these tags.
