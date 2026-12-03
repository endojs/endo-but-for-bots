---
id: script-assignment-patterns-tuple
kind: registry
target: rust
depends: [assignment-patterns, async-generators, script-async-generators-abi, script-wire-evolution, intrinsic-manifest-v17, store, fuel]
affects: [ASNPAT-RESTART-1, ASNPAT-COMPAT-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, METER-SCHEDULE-1]
---

# Script profile 42 tuple

| Field | Exact value |
| --- | --- |
| Script profile | 42 (AssignmentPatterns42) |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Twelve bytes after the existing magic | `02 00 2a 00 01 00 00 00 00 00 00 00` |
| Checkpoint | `42` |
| Meter schedule | `pigiron-script-work-42` |
| Intrinsic ABI | `locked-realm-bootstrap-v17` |
| Existing consumer invocation extension checkpoint | `42+consumer-invoke-1` |
| Existing consumer invocation extension meter schedule | `pigiron-script-work-42+consumer-invoke-1` |

Preserve v17 byte-for-byte, including realm permits, lock identities and initial
descriptor order.
The extension retains the inherited qualifier, version, and pinned authorities.
## Existing instruction bytes and profile-42 proof

Profile 42 adds no opcode, object tag, record family, flag or phase number.
A change to any of those encodings requires a separate reviewed ABI decision.
The new placements use the existing `Dup` (21) to retain the expression RHS,
pattern instructions (46–4f), reference consumers, and synchronous loop and
unwind instructions. No profile-42 feature bit or instruction immediate is
assigned. All offsets keep the predecessor function-relative byte convention.

In 42, allow the existing held-reference selectors in PatternGet (4c) and
PatternObjectRest (4d) in any verified pattern assignment region, including
expressions and synchronous loop heads. Keep the earlier for-await restriction
under each earlier profile. The little-endian count word retains bits 0–9 for
the exclusion count, bits 10–29 zero and bits 30–31 for selectors 0 none,
1 private receiver, 2 public receiver and raw key, and 3 super base and raw key
with the inherited extra receiver in derived code. PatternGet still has the
inherited separate retain byte. Array extraction already puts the extracted
value above any retained target operands. The ordinary Set, PrivateSet, and
SuperFinish consumers retain their own encodings and proof obligations.
For names use PatternResolve in Assign mode and consume with PatternBind.

Retain the inherited verification for all instructions and roles, including
super, private names and their matching write in unreachable code.
Prove structural operand layout, source and exclusion roles, reference pairing,
lexical layout, pending completions and ordered pattern and loop owners at
every reachable join and suspension site. Preserve frame role restrictions and
lexical private and super ownership. Require the pattern interval to consume
its own source and protected state. Do not let a jump cross protected ownership
or enter a private resumption consumer.

## Suspended references and work

The existing per-frame reference point is the resolve byte offset (big-endian
u32) followed by the base tag and the inherited tag-specific payload.
Under 42 permit tag 03 with no payload in the ordinary async, synchronous
generator and async generator frame kinds. Earlier rows retain their exact
frame-kind gates for 03. A 03 slot must resolve to Assign mode and the named
Script lexical cell in the stored home compartment, with no nearer captured
declarative cell. Verify this before dispatch. Preserve all other tags, lengths,
record ordering and owner namespaces. Do not re-resolve a stored Global or
Unresolvable reference from current guest property presence, since extraction
or suspension may have allowed intervening guest changes.

In 42, PatternBind for a saved Global Assign reference invokes strict
Global Environment Record SetMutableBinding: use the current declarative
binding if present, otherwise use the Object Environment Record.
If its binding object no longer has the property, throw ReferenceError.
This applies to inherited strict var binding patterns and for-await
assignment patterns as well as the new expression and loop placements.
Profiles through 41 retain the original direct property write for a
saved Global reference.

Meter each instruction and each nested operation at its inherited debit and
ordering. The extra RHS duplication pays the ordinary instruction dispatch
debit. Existing held-reference operand movement adds no variable debit.
Use the inherited scope lookup, property access and key conversion, allocation,
rest copy, iteration, close, unwind, suspension and publication debits.
A ScriptLexical reference restored from tag 03 uses the inherited tag-03
debit of one credit for its Script lexical cell validation, in addition to
the existing frame-kind scope and slot costs. Reuse the inherited fixed and
metered serialization work for the existing point shapes.
Freeze independently observed forward, abrupt close, wake and settlement
charges with exact-budget and one-short witnesses before qualification.
A fuel or system stop aborts the host turn, with no guest close or committed
writes from that turn. A caught guest abrupt completion retains previous guest
writes consistent with the ECMAScript operations.

Reopen resolves the stored tuple exactly.
Profile 41 and earlier accept their original Code, work, and manifest bytes.
A profile-41 reader rejects 42.
A successor can read both profiles' own durable lineages under their respective
contract.
Do not retag a previous lineage or accept mixed-profile Code, checkpoint,
schedule, manifest or extension identities.
Transfer preserves the selected tuple and exact owner relationships through
the inherited typed authority transport.
