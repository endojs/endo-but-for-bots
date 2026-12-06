---
id: native-aot-combined-values
kind: registry
target: rust
depends: [native-aot-suspended-admission]
affects: [IH-AOT-VERIFY-1]
---

# Native AOT combined profile ordinary value rules

Profile 5 extends the rooted strict Script verifier with the following rules in both contexts.
Profiles 3 and 4 keep their existing width, operand, binding, and function rules.

| Instruction | Width and transfer |
| --- | --- |
| `NULL`, `TRUE`, `ARRAY` | One byte. Push an ordinary value. |
| `INTEGER_2` | Three bytes. Push an ordinary value from a signed little-endian 16-bit literal. |
| `STRING_2` | Opcode, unsigned little-endian 16-bit length, then that many payload bytes. Apply the rooted string rule: the payload consists of nonzero ASCII bytes followed by exactly one zero. |
| `LESS` | One byte. Replace the top two ordinary values with an ordinary value. |
| `AT` | One byte. Require an ordinary base and key, and replace the top slot with a computed-key marker. |
| `NEW_PROPERTY_AT` | Three bytes. Require embedded `INTEGER_1 0` and consume the ordinary base, computed-key marker and ordinary value in stack order. |
| `NEW_PROPERTY` | Keep the existing rooted transfer and additionally allow the embedded `NAME_FLAG \| METHOD_FLAG` method descriptor. |
| `RUN_TAIL_1` | Two bytes. Apply the same call-frame transfer as `RUN_1`. |
| `LET_LOCAL_1` | Two bytes. Require an ordinary value at the stack top and initialize a fresh local as mutable. The existing catch-declaration transfer still creates a catch local. |
| `SET_LOCAL_1` and `PULL_LOCAL_1` | Two bytes. Require an ordinary value and a temporary or initialized mutable local. Retain the source for SET and pop it for PULL. Existing catch selector restrictions still apply. |
| `GET_LOCAL_1` | Also allow an initialized mutable local. |
| `REFRESH_LOCAL_1` | Two bytes. Require an initialized mutable local. Preserve the stack and binding shape. |
| `UNWIND_1` | Also allow removing a single initialized mutable local when its name does not shadow a surviving binding. Handler cuts still govern the scope that can be removed. |
| `CONSTRUCTOR_FUNCTION` and `END` | Ordinary strict constructor bodies use rooted inline body and capture verification. A synchronous nested function may end with `END` at the entry's exact end and with an empty operand stack and no outstanding branches, using the frame's default result if unset. |

Instruction payloads stay within the verified entry. Embedded property descriptor bytes
are part of a single instruction, so they cannot be targets. Computed-key markers have the
same restrictions as for `AT_2`. Wide literal payloads count against input-byte work, including
the string content validation scan. All added ordinary transfers retain the existing stack,
scope, edge, and scratch limits.

Independent byte vectors use the following instruction names and immediate bytes.
Each fragment starts with an empty operand stack unless specified.

| Fragment | Verdict at the last instruction |
| --- | --- |
| `ARRAY INTEGER_1 00 AT INTEGER_2 00 10 NEW_PROPERTY_AT INTEGER_1 00` | Accept with empty stack. |
| `ARRAY INTEGER_1 00 INTEGER_1 01 NEW_PROPERTY_AT INTEGER_1 00` | Refuse because the key was not converted. |
| `ARRAY INTEGER_1 00 AT INTEGER_1 01 NEW_PROPERTY_AT INTEGER_1 01` | Refuse the computed descriptor flags. |
| `STRING_2 02 00 41 00` | Accept with one ordinary value. |
| `STRING_2 02 00 00 00` | Refuse the embedded zero. |
| `STRING_2 03 00 41 00` at entry end | Refuse the truncated payload. |
| `NEW_LOCAL 01 00 INTEGER_1 00 LET_LOCAL_1 01 POP REFRESH_LOCAL_1 01 INTEGER_1 01 PULL_LOCAL_1 01 UNWIND_1 01` within a reserved frame | Accept and restore the empty binding and operand stacks. |
| The same local vector with `CONST_LOCAL_1` in place of `LET_LOCAL_1` | Refuse the refresh of a constant. |

## Retained ordinary callable witness

At each publication boundary and reopen, the witness resolves the child association by owner
and child identity, then checks each retained ordinary method against the verified mapped
artifact. The callable must have that child's global, an exact linked segment and verified
nonroot body range, the arity encoded by its strict prologue, and the expected method's home
object. The method's linked property name must identify its own data property on that home.

The closure environment must have the environment instance and behavior header used by the
VM. The ordered list must have exactly one stored closure for each verified capture. Each
stored closure must reference a live variable cell and carry the binding name obtained from
its verified lexical source in the linked code. The check returns the verified entry and
ordered cell IDs.

The shared increment alias has the same callable identity as the shared increment method.
The shared increment and read methods capture the same single cell. The isolated increment
and read methods share a distinct cell. The home methods have no captures and belong to their
respective home objects. The check reads authoritative VM state without executing guest code
or recording additional persistent rows.
