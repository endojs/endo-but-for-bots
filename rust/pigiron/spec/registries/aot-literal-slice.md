---
id: aot-literal-slice
kind: registry
affects: [AOT-LOWERING-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-EXECUTION-1]
---

# First artifact slice

This draft registry fixes the smallest executable slice of the
[v1 artifact envelope](../decisions/aot-artifact.md).
Its compiler accepts exactly one ASCII digit from `0` through `9` immediately followed
by a semicolon, with no additional code units.
The resulting strict Script completes with that digit's Number value.
This is a fixture and first implementation gate for `strict-core-v1`.
The broader profile and its portable compatibility contract require the remaining registry
assignments and acceptance evidence.

## Encoding

Use the v1 56-byte header as specified by the artifact decision, with wire version,
profile and goal all `1`, reserved and required features all zero, and body length `63`.
Use the exact Script source digest from the header contract.
The sole execution entry is function index zero.
Section records and operands use little-endian fields.

| Section | Payload bytes | Payload in field order |
| --- | ---: | --- |
| Constants | 13 | `u32` count `1`, `u8` constant tag `0x01` for Number, eight-byte IEEE 754 binary64 Number |
| Functions | 24 | `u32` count `1`, followed by the function record below |
| Imports | 4 | `u32` count `0` |
| Code | 6 | `CONST 0` followed by `RETURN_SCRIPT` |

The Number payload must be one of the binary64 encodings for positive zero or positive
integers one through nine. Negative zero is outside this fixture slice.
Each section is preceded by its `u32` payload byte count, as in the v1 envelope.
The entry's function record is exactly 20 bytes.

| Record offset | Field type | Field | Value |
| ---: | --- | --- | ---: |
| 0 | `u32` | Code offset relative to the start of the Code payload | 0 |
| 4 | `u32` | Code byte length | 6 |
| 8 | `u16` | Arity | 0 |
| 10 | `u16` | Local slots | 0 |
| 12 | `u16` | Captures | 0 |
| 14 | `u16` | Maximum operand depth | 1 |
| 16 | `u16` | Exception records | 0 |
| 18 | `u16` | Reserved | 0 |

| Opcode | Operands | Stack precondition | Operation and successor |
| --- | --- | --- | --- |
| `0x01` `CONST` | `u32` constant index | Empty | Push the Number from constant index zero and advance to the next instruction |
| `0x02` `RETURN_SCRIPT` | None | Exactly one Number | Pop it and complete the Script normally with that value, with no successor |

The verifier starts at code offset zero with an empty operand stack.
The only legal instruction boundaries are offsets 0 and 5.
It checks the constant index and stack effect and matches the declared peak depth to
the inferred depth of one.
There are no handlers, implicit return paths, branches or secondary entries.
Reject any length, count, tag, opcode, operand, reserved field or metadata outside this
slice before publishing a verified entry. A byte-complete input for this slice has 119 bytes.
Check total and section lengths before interpreting records and use the stated fixed limits
without reserving memory from input-provided counts.
The source digest is opaque to structural verification and does not authorize execution.
Where a source binding or compartment grant is required, apply the
[admission checks](../nodes/aot.md#requirements) separately.

## Golden artifact

For `1;`, assemble the bytes below in line order. Line breaks only show the header and
section boundaries. There is no trailing byte.

```text
50 49 47 49 52 4f 4e 00 01 00 01 00 01 00 00 00 00 00 00 00 3f 00 00 00
35 12 62 10 a4 35 6f 35 d7 98 08 31 72 96 ae 59 d0 2a 5a 7b 99 5c d6 93 78 cc d9 db 08 55 2e 51
0d 00 00 00 01 00 00 00 01 00 00 00 00 00 00 f0 3f
18 00 00 00 01 00 00 00 00 00 00 00 06 00 00 00 00 00 00 00 00 00 01 00 00 00 00 00
04 00 00 00 00 00 00 00
06 00 00 00 01 00 00 00 00 02
```

Derive the source digest independently by hashing the concatenation with SHA-256.
Use the ASCII bytes of `pigiron-source-v1` followed by a zero byte, two `u16` fields
with value one, a `u32` source code-unit count of two and UTF-16LE source bytes
`31 00 3b 00`. The four section offsets in the artifact are 56, 73, 101 and 109,
including each section's byte count. The binary64 bits for one are `0x3ff0000000000000`.
Hashing the assembled 119 bytes gives artifact identity
`30da0555f9bbd11b2ab1fa89158a78a63a9351079d0476837e4a84fec81203d5`.
Verify and execute with the compiler and source unavailable. Expect Number `1`.
This fixture exercises the code format and verifier independently of heap,
intrinsic manifest and fuel registry versions.
The [fuel registry](fuel.md) gives the execution debit and exhaustion vectors
for the same two instructions.

| Mutation, with offsets measured from artifact start | Required slice result |
| --- | --- |
| Replace offset 8 with `02` | Reject incompatible wire version |
| Replace offset 20 with `40` | Reject body length mismatch |
| Replace offset 56 with `0c` | Reject section length mismatch |
| Replace offset 64 with `02` | Reject unsupported constant tag |
| Replace offset 95 with `02` | Reject mismatched declared operand depth |
| Replace offset 113 with `02` | Reject return on an empty operand stack |
| Replace offset 114 with `01` | Reject constant index one |
| Replace offset 118 with `ff` | Reject unknown opcode |
| Remove the last byte or append `00` | Reject total length mismatch |
| Replace offsets 71 and 72 with `00 40`, retaining the original header | Structural verification succeeds. Authenticated admission for `1;` fails because the compiler-established binding refers to the original artifact. |
