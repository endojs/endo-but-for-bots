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
This slice reserves order records for future traversal operations.
Both point count and encoded size for these operations are independent of collection size.

Arrays in this slice support holes and stable length. Writing an index greater than or equal
to the length updates it. An explicit length assignment can grow the array.
Canonical decimal indices are in 0 through 2^32−2.
Byte views refer to an ordinary object identity for their backing buffer. Unwritten pages are
all-zero. A subarray uses the same backing identity and a checked range within its parent.
Page writes that leave the entire page zero delete its record. Reads of the entire window
are explicit operations intended for bounded byte output.
This point slice leaves the full language object descriptor, collection iteration, array length reduction, reclamation,
BigInt, Symbol, resizable buffer and detachment contracts for later implementation.
