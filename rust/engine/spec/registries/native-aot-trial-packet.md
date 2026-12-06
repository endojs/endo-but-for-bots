---
id: native-aot-trial-packet
kind: registry
target: rust
depends: [native-verified-artifact]
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-AUTHORITY-1, IH-AOT-RESTORE-1]
---

# Disposable strict Script artifact packet

Use separate compiler and loader binaries and disposable store copies.
Assign the mnemonic tuple IH-AOT-TRIAL-1 and wire value 1 only within this packet.
A release identifier, key service, migration or replacement VM is unnecessary.

## Portable bytes

All envelope and metadata integers are unsigned little-endian.
Record offsets count bytes from the start of the unlinked code section.
The existing opcode-specific encodings inside that section retain their pinned widths and byte order.

| Offset | Bytes | Value |
| --- | --- | --- |
| 0 | 8 | ASCII IHAOT001 |
| 8 | 2 | Envelope version 1 |
| 10 | 2 | Profile 1, strict Script with trial endowments |
| 12 | 2 | Goal 1, Script |
| 14 | 2 | Reserved zero |
| 16 | 4 | Required features zero |
| 20 | 4 | Exact code bytes |
| 24 | 4 | Exact symbol atom bytes |
| 28 | 4 | Exact metadata bytes |
| 32 | 32 | Source context digest |

The header is 64 bytes. Sections follow in code, symbol and metadata order.
Allow no padding, extension, or trailing bytes.
Keep the code as the compiler's unlinked XS bytecode payload.
The symbol atom starts with a u16 count including reserved id zero.
Use count 1 for an empty atom. Encode each remaining symbol in existing canonical CESU-8
followed by a zero byte, in compiler id order. Reject duplicate names and noncanonical code
units by decoding and checking exact re-encoding. Let opcode rules govern embedded constants
with signed zero and UTF-16 tested on compilation and execution.

Metadata starts with u16 counts for entries, capture descriptors, handler descriptors and
suspend descriptors, in that order. Tables are contiguous in the same order.

- An entry record is 20 bytes. Encode u32 start and exclusive end, then u16 lexical parent
  entry index, local count, capture count, maximum operand depth, first capture record and
  first handler record. Use parent 65535 for Script entry zero. Require parents to precede
  their children. Use the existing inline nested function layout, ordered by increasing
  entry start. Check distinct starts and properly nested code ranges. The instruction
  following each inline body is a parent successor, and the child has an independent entry.
- A capture record is 8 bytes. Encode u16 owner entry, u16 source entry, u8 source kind
  (0 local, 1 capture), u8 reserved zero and u16 source slot. Records are in owner and
  target slot order. Require the exact lexical parent and visible binding, including
  scope at closure construction. A numerically valid slot belonging to a different
  scope is invalid. Derive scope identity and visibility from verified lexical transfer
  rules and instruction positions, independently of claimed record values.
- A handler record is 20 bytes. Encode u16 owner entry and kind (0 catch, 1 finally),
  u32 inclusive start, exclusive end and target, then u16 operand and lexical depth.
  Order by owner, start, end and target. Require exact protected ranges and nested
  handler stack according to the verified opcode transfer rules.
- A suspend record is 20 bytes. Encode u16 owner, u8 kind (1 Await), u8 pending mask
  (bits 0 normal, 1 return, 2 throw; other bits zero), u32 suspend instruction and
  resume cursor, then u16 live operand count, local count, handler depth and reserved
  zero. Order by owner and suspension instruction. Each row exactly matches a
  supported suspension successor derived from verifier state. Preserve the precise
  active handler identities, operand categories, lexical scope shape and permitted
  completion state in that derived state. A resume point within an instruction or
  at an unrelated instruction start is invalid.

When an entry owns no captures or handlers, its first index is the insertion offset from
the preceding groups. Every metadata record must have exactly one declaring owner.
Compare complete reconstructed metadata with the supplied metadata before admitting code.

The source context digest is SHA-256 over ASCII IH-AOT-TRIAL-SOURCE followed by a zero byte,
then u16 profile, goal and context, u32 code unit count, and exact UTF-16LE code units.
Context 1 means an ordinary strict compartment Script mapping. Context 2 means a trusted
native input Script. Neither denotes lexical eval or a dynamic function constructor.
There are no configurable semantic compile options in this trial.
The artifact id is SHA-256 of the complete envelope and its sections.
The exact source/context association comes from the trusted compiler's output catalog and
must agree with its source digest. Application-supplied associations convey no authority.

## Limits and verification

| Resource | Inclusive trial cap |
| --- | ---: |
| Source or lookup UTF-16 code units | 4,096 |
| Envelope bytes | 262,144 |
| Code bytes | 131,072 |
| Symbol atom bytes | 32,768 |
| Symbols or entries | 1,024 each |
| Captures, handlers or suspend records | 2,048 each |
| Locals, captures or operands per entry | 256 each |
| Total decoded instructions | 16,384 |
| Peak verifier working storage excluding input | 8,388,608 bytes |
| Verifier work per artifact | 1,048,576 units |
| Catalog artifacts, grants or live continuation descriptors | 64 each |
| Cold verifier input per open | 262,144 decoded artifact bytes and 1,048,576 work units |

Preflight size and count limits before reserving memory. Treat checked arithmetic overflow as
limit failure. Debit one work unit per input byte examined, decoded record, instruction,
traversed edge and abstract slot read, write or comparison. Debit repeated work each time.
Track actual scratch capacity as well as parse results. Use the same exact limit and one-below
control on cached and cold independently requested verification. Reusing an already verified
immutable handle incurs no new verification request and cannot confer a different guest receipt.

Pin the compiler opcode source SHA-256
8cab905cf74efb68bada037c2268f3d07d81ef6edf07cf3d8caaaa560587fbf8 and VM opcode source
64009a7e523921a8163e476062723a190a0540b8a51ab28e4c60fc26a26ef7e9.
Admit the literal packet first. Its only body opcodes are BEGIN_STRICT with zero
parameter byte, INTEGER_1 with a signed byte, SET_RESULT and RETURN.
The complete combined fixture expands this set through checked compiler output and a reviewed
transfer-rule manifest for every admitted opcode, operand, native capability and execution edge.
Reject any unchecked instruction, alias or native dispatch before a verified handle becomes
available. Leave an explicit failed or missing observation for any unsupported combined case.
Do not use successful execution as a substitute for independent verification.

## Non-compiling authority

Preassign root identity 0 and child identities 1 and 2 in the controlled fixture.
Identity is the persistent environment identity bound by the trusted creation input, with
recorded root tuple and creation occurrence, independent of process slot addresses.
A disposable trusted catalog binds identity 1, context 1 and exact source to its artifact
and entry. Resolve after reopen by matching the same external catalog digest. For the
positive second-child control provide a new disposable history with the additional pregrant.
Pregrant child 1 both the combined program and the separate probe
`globalThis.home;` for post-reopen admission.
Keep child 2 without either grant in the shared fixture.
Do not grant dynamically, inherit from a parent, persist live host handles or renew authority.
Reject missing or mismatched catalog, grant or target identity before requested execution.

Use the normal compartment evaluate receiver and argument evaluation, then require an actual
String argument. No guest coercion or source parser runs at this boundary.
Use guest TypeError for a non-String, and guest EvalError with stable message
"source not admitted" for an unknown exact String or a missing target grant.
An oversized String gets guest RangeError before lookup. Use separate trusted-input
admission errors for analogous outer API refusals. The M3 rules govern effects already
performed by ordinary evaluation of receiver and argument expressions.
Direct and indirect eval refuse string execution, retaining ordinary non-string pass-through.
Deny Function, GeneratorFunction, AsyncFunction and AsyncGeneratorFunction source construction,
including inherited constructor aliases. Retain the existing locked-down inert stand-ins and
their TypeError with message "secure mode", without coercing arguments. Any actual dynamic
constructor entry reached in a host-policy probe uses ordinary argument coercion followed
by EvalError and cannot compile. Record which route each probe exercised.
Reject Module and dynamic import during offline compilation and disable host loader fallback.
For guest-origin code declare source text unavailable and return the stable exact reflection
result "function () { [native code] }". Test this for anonymous retained callables before
and after reopen. Preserve standard reflection of built-ins under the retained profile.

The source lookup is a bounded sorted catalog scan with precharge at the map-match site.
After successful String and length checks, debit 16 + 16*n raw units for n UTF-16 code units,
once on either hit or refusal. The 1,201-code-unit combined source costs 19,232 raw units.
Each 16-code-unit home probe costs 272 raw units, including the child 2 refusal.
Cap entries at 64 and compare exact units. A copy or lookup
cache is physical and cannot change this debit. Count separately the inherited call,
argument evaluation, callback and exception events.
Freeze this new charge under a trial schedule identity even when all inherited charges match.

## Runtime compatibility

Use immutable verified unlinked bytes as the only executable source. Rebuild linked buffers
from them using the selected restored symbol map. Treat any persisted linked cache as data,
and reject a present cache that differs from deterministic relinking before exposing a handle.
An absent optional cache is acceptable. Missing required immutable bytes, a substituted
valid entry, an invalid binding layout or a mismatched cache causes refusal.
A suspended frame cross-checks verified entry and shape with its separately recorded pending
reaction anchor. The anchor and frame bind the same suspension occurrence and site.
These consistency checks detect independent corruption. Checkpoint authenticity and
trusted catalog authenticity come from their existing trusted storage boundary.

On open validate bounded live execution metadata and verify artifacts needed for the active
root and retained frames under open limits. A separately addressable unrelated cold artifact
body is untouched through close. Missing or corrupt cold body fails on first explicit
admission of its entry, before guest execution or write, and leaves the head readable.
Control that corrupted metadata required at open fails there. Exercise both directions of
compatibility on copy-on-write files. The new loader refuses a historical tuple before writes
and its legacy reader still executes it. The legacy reader refuses the new tuple before
writes and the new loader still reopens it. Check unsupported version and known corrupt
bytes separately. There is no trial conversion.
