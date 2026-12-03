---
id: script-optional-chains-and-logical-assignment-abi
kind: registry
target: rust
depends: [optional-chains-and-logical-assignment, script-optional-chains-and-logical-assignment, script-wire-evolution, script-private-class-elements-abi, heap-point-records, store, fuel]
affects: [CHAIN-VERIFY-1, CHAIN-RESTART-1, CHAIN-COMPAT-1, CHAIN-METER-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Optional chains and logical assignment ABI

## Proposed tuple

| Profile | Wire | Goal | Reserved | Checkpoint | Delivery schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- | --- |
| 39, OptionalChainsAndLogicalAssignment39 | 2 | 1 | zero | `39` | `pigiron-script-work-39` | `locked-realm-bootstrap-v16` |
| 39 with retained consumer delivery | 2 | 1 | zero | `39+consumer-invoke-1` | `pigiron-script-work-39+consumer-invoke-1` | `locked-realm-bootstrap-v16` |

The header after the magic starts `02 00 27 00 01 00 00 00 00 00 00 00`.
Keep section and row layouts, instruction offset conventions, source and
Code identity derivations and all heap point and checkpoint record codecs.
Apply exact row lookup at provisioning, Code admission, continuation,
reopen and transfer. The new instruction and its proof are available only
under the new tuple. Earlier tuples keep their original gate decisions,
diagnostics, canonical bytes, object relationships, grants and tariffs.
Selection awaits graph review and independent native evidence.

## Optional chain lowering

Use existing `JumpIfNotNullish`, which retains its tested Value on both
edges. On the skipped edge pop the tested Value, discard a saved receiver
when present, push the consuming context's canonical short-circuit result
and jump to its join. The other edge uses the original operands.
Use ordinary public `Get`, `Delete`, private `PrivateGet`, super `SuperGet`
and inherited call, spread and tag lowering. For a super callee use
`SuperGet(1)` to produce the effective receiver and callee. For an ordinary
public or private member use the inherited receiver duplication before the
get. A nonreference callee uses the inherited undefined receiver.
A whole contiguous chain can use one finish join per consumer and share
compatible short exits. Bound work and Code size by decoded segments and
operand instructions. Nested optional chains in keys or arguments have
their own joins.

The successful terminal Reference need only be lowered for its next
consumer. Value context joins on one Value (undefined on skip).
Call, optional-call base and tag context joins on receiver and already-read
callee (two undefined Values on skip), so grouping carries the successful
receiver without a sentinel or new Reference operand.
Delete context joins on one result (true on skip).
Ordinary member evaluation outside grouping consumes the inner Value.
An invocation outside the chain still uses its ordinary argument order.
All joins are ordinary verified forward branches. They preserve any outer
live builders and Reference suffix, and cannot enter the middle of a
protected region, builder or Reference capability.

## Logical member branch

Reserve one proposed instruction under row 39 only.

| Byte | Instruction | Immediates |
| --- | --- | --- |
| `84` | LogicalMemberBranch | mode u8, join byte offset u32 little-endian |

The mode is three times the target kind plus the condition code. Target
kind 0 is ordinary public member, 1 is super, 2 is private. Condition code
0 denotes `&&=`, 1 denotes `||=`, 2 denotes `??=`. Reject modes above
eight. The offset is relative to the owning entry and names a decoded
instruction boundary strictly later than the branch and setter.
For a join at byte offset 32, representative encodings are
`84 00 20 00 00 00` (public `&&=`),
`84 04 20 00 00 00` (super `||=`) and
`84 08 20 00 00 00` (private `??=`).

Input has its exact pending reference below one old Value. Public input
comes from adjacent `GetMemberReference` and contains receiver and
canonical key. Super input comes from adjacent `SuperGet(2)` and contains
the exact canonical non-head pair, including its third effective receiver
slot in a derived context. Private input comes from adjacent
`Dup; PrivateGet(name)` and contains the ordinary base Value.
On a successful test for writing, drop the old Value and fall through
with the full verified reference. On short-circuit consume the reference,
retain the old Value, and jump to the join.
The write arm evaluates the RHS and ends with the exact matching setter at
the instruction immediately preceding the join: `SetMemberReference`,
`SuperFinish(0)` with the verified canonical key or `PrivateSet(name,0)` respectively.
Both edges join on one ordinary Value above the enclosing operand floor.
No marker or new lookup is needed for inherited identifier logical assignment.

## Verification and recovery

Index producer, branch, setter and join per logical site. Require single
sequential entry from the exact producer into the branch and from the
proved RHS into its setter. For private input, the only ordinary
predecessor of the matched `PrivateGet` is the adjacent `Dup`.
This proves its consumed receiver and retained receiver are the same
Value. Prove that pair before treating the retained slot as a private
logical reference. Where multiple RHS edges converge, they
join on an ordinary instruction before the setter. A `Nop` suffices.
Internal edges stay in the arm or complete via admitted abrupt protected
exits. Only the matching short branch and the setter can leave the arm
normally. Ordinary external entries may reach the join only under the exact
ambient layout given by the inherited proof. Reject ordinary branch ingress from
outside the arm, bypass of its setter, marker escape, mismatched role or
owner, split or overlapping regions, and incompatible join layouts.
Nested logical arms structurally nest. A join may be an enclosing
consumer after its nested producer and arm finish. The short-circuit edge
removes only the selected top role and cannot consume a lower reference,
literal, spread, iterator-yield or binding-pattern slot.
Use exact proof of canonical super base/key and the same private owner
and ordinal at both access sites. Super target kind 1 (branch modes 3 through 5) never reuses a loop-head super
role. During verification protect the private receiver as a one-Value
role through the write arm and consume it only at its matching setter.
A compiler-only syntactic role does not alter the Value codec.

Check branch boundaries, nesting, role production and private ownership
even in dead code. Validate each disconnected logical expression from
its syntactic producer with an abstract ordinary prefix and enforce
exact shapes through both successors, under the inherited state and
nesting bounds. Share proofs for nested intervals; do not rescan entire
subtrees at every branch. Dead public/private inputs require their local
producer shape. Dead super inputs additionally require the inherited
home, derived receiver and super-reference interval proof.
Verify class discovery and lexical captures with their inherited proof
before considering reachability.
Attribute each site and interval to its decoded instructions. Bound
index and work storage by inherited artifact and verifier limits using
checked arithmetic. Count each pending reference within the 1,024 ordinary
operand slots and 256 active protected regions. A logical site counts once
for its pending reference even when the inherited producer already protects it.
Nested sites and all other live regions count towards the same bounds.
Test position and stack arithmetic before allocation or mutation.

An await, yield or iterator delegation inside the surviving arm records its
ordinary operands at the inherited Code offset. Existing protected role
projections describe an ordinary member pair and canonical super reference
with their inherited shape and type checks. The retained private receiver
uses the existing operand Value encoding and an inferred position and
producer selected by verified Code.
Before guest reentry, validate each retained private receiver as a guest object.
A live internal derived-constructor scope in that slot is a corrupt checkpoint.
Apply the same rule when validating an explicit heap transfer.
The resume debit includes one unit for the operand point.
A heap object costs two further units for the object frontier and guest metadata.
A manifest Native reference is checked against the pinned manifest.
A ByteOut reference costs five further units for the frontier, function metadata,
authority home, compartment global and global metadata.
Charge each reached read once, using the receiver check at the original operand slot.
The producer established the brand by a successful private read. Recovery
does not repeat that lookup. The setter performs its inherited checks at
execution. The verified private use site selects the same lexical authority after wake; the receiver value
is not reconstructed from source.
No transient Reference Value, new saved tag or side point is required.
Recovery reestablishes exact Code, arm role and operand layout before
dispatch. Validate the same layout on explicit transfer.
Resume continues at its ordinary successor. It does not replay the
reference formation, getter, base check, key conversion, branch test or
earlier effects. Abrupt completions retire just the departed roles under
the existing protected unwinding rules.

## Metering and atomicity

Charge the new branch one inherited instruction dispatch and no additional
guest or store work. Its stack cleanup is bounded by three reference
slots. Optional chains charge existing dispatched instructions. The
skipped edge does not charge key expression, lookup, allocation, call,
iterator or RHS work. The chosen arm uses inherited Get, Put, private
authorization, coercion, restart and callback tariffs.
Snapshots, fuel exhaustion and interrupted work obey existing delivery
atomicity. Exact and one-short fuel controls cover each arm, a resumed
write, and a skipped host or guest callback.
