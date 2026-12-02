---
id: script-for-in
kind: registry
target: rust
depends: [script-promise-methods, script-for-of, script-binding-patterns, script-indexed-descriptors, heap-point-records, test262]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-OBJECTS-1, LANG-COMPLETION-1, LANG-ASYNC-1, AOT-FORMAT-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, TURN-QUIESCENCE-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Strict synchronous for-in

Use the pinned [ECMAScript 2025 baseline](../upstream/ecma262.md), specifically
[ForInOfStatement][loop], [EnumerateObjectProperties][enumerate] and
[For-In Iterator Objects][cursor].

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| For-In (11) | 1 | 1 | 2047 | 11 | `pigiron-script-work-11` | `locked-realm-bootstrap-v5` |

Require feature bits zero through ten.
Inherit profile 10 admission, intrinsics and profile agreement across compile, install,
reopen and transfer.
Select the successor for a fresh group at an administrative safe point.
Profiles through 10 retain their existing artifacts, checkpoints, admission and charges.
The enumeration machinery has no guest object, intrinsic, or ambient authority.

## Source and bindings

Parse the three synchronous for-in productions in their actual grammar positions.
Apply the assignment head's `let [` lookahead restriction and the enclosing Yield and Await
parameters.
An assignment head admits an existing strict simple identifier or member assignment target.
A declaration head admits exactly one BindingIdentifier or admitted BindingPattern, with
`var`, `let` or `const` and without a head initializer or declarator list.
Admit the full inherited Expression with In enabled on the RHS, including comma expressions.
Disambiguate the head delimiter from `in` inside nested expressions using the grammar's
In parameter, including in computed names and parenthesized expressions.
Retain the distinct for-of AssignmentExpression RHS and classic-for productions.
A valid destructuring assignment head is deferred under the inherited AssignmentPattern
boundary. An invalid target or malformed pattern is a syntax error.
The synchronous statement introduces no `for await (... in ...)` production.
Annex B initializers, labelled function bodies, optional-chain assignment targets, and strict
restricted binding or assignment identifiers do not enter executable artifacts.
Inherited unsupported forms within a head or body remain unsupported.

Check the entire source, including unreachable statements and nested functions.
For a lexical head, compute BoundNames, including pattern leaves, and reject duplicates,
a bound name of `let`, and overlap with the body's VarDeclaredNames.
Collect all var leaves for the enclosing Script or function instantiation and check its
declaration conflicts, including for an empty loop or a head in unreachable code.
Check strict binding and reference identifiers after escape decoding and apply the inherited
label and transfer checks within each function.

For a parse-phase Test262 proof, require a recognized production and a matching strict error
rule. A token search alone gives no proof.
Record the offending production and token span for an initialized or multiple declaration
after the parser identifies a for-in head, invalid strict assignment target after target or
cover refinement, duplicate lexical BoundNames, lexical head/body conflict, and invalid
labelled transfer. Apply inherited proof rules for malformed binding patterns and other
recognized early errors.
A valid excluded form, quota failure or unclassified parser failure reports its own
admission outcome. A TDZ read or failed strict PutValue reports a runtime Throw.
Certified errors precede harness and body evaluation.

Evaluate the RHS once.
For a lexical head, evaluate under a temporary declarative scope with one mutable
uninitialized cell per BoundName, exit that scope, and then complete GetValue on the selected
reference. Reuse the inherited head-name/reference and binding-pattern lowering, including
preserving the selected binding across the environment change and through parentheses.
Skip the temporary scope for an empty BoundNames list, as for for-of.
A closure created on the RHS retains its original temporary scope.
An abrupt RHS or GetValue creates no enumeration record.

For null or undefined, finish normally with present undefined and perform no target or body
evaluation. For every other admitted value use the existing ToObject semantics in the
executing realm, including string index properties and the primitive's admitted prototype.
For Number and Boolean, inherit the existing boxing fallback in the absence of specialized
prototypes in this manifest. Newly admitted primitives must define their boxing semantics.
A private representation of a boxed primitive is allowed when it preserves the same
internal-property semantics and its identity stays private.
No Symbol.iterator lookup or call occurs.

For each yielded name, enter and initialize a fresh lexical environment for let or const,
with existing binding-pattern initialization when applicable.
Var and assignment heads introduce no new environment.
Resolve var or identifier assignment at the iteration site and perform strict PutValue.
For a member assignment, evaluate its base and key on each yield, then perform strict
PutValue with the ordinary receiver and key conversion. Run inherited assignment and binding
callbacks in their usual order. These operations contribute no statement completion.
A head or body Throw propagates through the enclosing protected phases.
Each iteration's lexical scope is left on all exit routes and remains available to closures
that captured it.

## Enumeration

A live record has a current object, a key snapshot and cursor for the current object, a
visited-name set shared across prototype levels, and the existing loop accumulator V.
Snapshot a level only when a step first reaches it. Obtain the string subsequence of the
object's own keys in its ECMAScript internal-method order, retaining each exact UTF-16 name.
For ordinary objects this means array-index names first in ascending numeric order, then
other strings in creation order. Include the established own keys of admitted indexed
exotics, virtual properties such as Array and String length, and canonical intrinsic
descriptors. Use the admitted TypedArray own-key order as the deterministic choice for that
ECMAScript exception. Symbols never enter the snapshot or visited set. Each prototype level
has its own order.

Take the next name from the current snapshot. If visited, skip it without another descriptor
lookup. Otherwise get its current own descriptor using internal property semantics. If absent,
skip it without marking it visited. If present, remember the name even when nonenumerable,
and yield exactly when its current Enumerable flag is true. Never invoke its getter or fetch
its value through property Get. Read only the descriptor information needed for presence and
Enumerable. Integer-indexed presence and flags can be derived from view metadata without
loading backing bytes. Never traverse the value graph.

For each stored own string property in format 11, maintain a separate Heap point
with byte 22 (decimal) followed by the same object identity and UTF-16 name suffix
as the existing byte-2 property key. Its exact one-byte value is 0 for nonenumerable
and 1 for enumerable. Every creation, redefinition and deletion, including during
bootstrap, stages the two records atomically. Virtual properties use their established
metadata. A step reads at most one flag byte and never transfers the packed property
value or accessor record. Validate the flag against the complete descriptor, including
absence on deletion, during explicit image import. Reject orphan or missing flags.
Earlier formats retain their original records. The property operation's existing debit
covers maintaining this point.
On snapshot exhaustion, discard it, read the current object's current internal prototype,
and continue at that object, or finish at null. Skip shadowed names on every prototype,
including those shadowed by nonenumerable properties.

This profile keeps this algorithm in the presence of mutations. An added name cannot enter a
snapshot already taken for that object. An addition on a level yet to be reached can appear
when that level is snapped. Deletion before a candidate's examination ignores the absent
property and can expose a same-named property on a later level. Recreating a captured name
before its examination uses the current descriptor at the original snapshot position.
After a name has been marked visited, deletion, recreation and Enumerable changes leave it
visited. Read a changed prototype link only when leaving the current level. All cases remain
subject to prototype integrity checks and traversal quotas.
Proxy, module namespace and other inherited excluded exotic forms remain excluded.

## Control flow and verification

Extend the inherited interval verifier and routing from [for-of](script-for-of.md) and
[binding patterns](script-binding-patterns.md) with a distinct for-in interval kind.
Reserve the following opcode bytes in profile 11. Immediate offsets are function-relative
u32 little-endian.

| Hex | Instruction | Contract |
| --- | --- | --- |
| 53 | ForInAcquire | Exit offset immediate. Consume RHS and initialize V. Nullish input goes directly to the verified Break sink with V. Otherwise install the private record and enter the immediately following ForInStep. |
| 54 | ForInStep | No immediate. Use the innermost live for-in record. On yield push one String, reserve the saved V slot and reset current completion to Empty. On exhaustion remove the record and go to its Break sink with V. |
| 55 | ForInRepeat | No immediate. Merge present body completion into V or restore saved V, consume its saved slot and dispatch to the same interval's step. |

Reuse the inherited ForOfHeadName and ForOfSetMember helper contracts for lowering head
reference resolution and member PutValue. Their behavior is independent of the loop kind.
Retain the same interval boundaries, unique Continue and Break sinks, saved V slot
ownership, lexical and operand prefix checks and combined path nesting as for-of.
ForInAcquire nullish exit and ForInStep exhausted exit use the same verified post-pop base.
Any guest-Throw edge from acquisition has the parent path, with the RHS consumed.
Any guest-Throw edge from a step consumes the record before routing, with the acquire
base and no yielded operand or saved V slot.
Check source operations that can fail during target initialization with the ordinary
yielded-path operand and unwind rules.
Check all structural boundaries even in unreachable code, including mismatched interval
kinds, direct entry into a live loop, branches around step and repeat, sink and trim
mismatches, and crossing a protected or pattern interval.
The verifier derives mixed loop kinds and acquire offsets at each instruction and Await.

Use the existing body completion bookkeeping and UpdateEmpty with the loop's V.
A present body value replaces V on normal completion or a same-loop continue.
Start V at present undefined. Break targeting this loop consumes its targeted completion
at the Break sink. Cross-loop, labelled, Return and Throw routes observe the existing
protected-region and binding-pattern unwinding order.
A transfer staying in the loop retains its enumeration record. Leaving the loop drops it
once after processing inner entries. No iterator return lookup, IteratorClose or callback
belongs to discarding a for-in record. An enclosing for-of or binding iterator still
closes when its own rules require it.
Fuel, quotas, corruption and infrastructure failures follow the engine failure channel.

## Bounded state

Only consult the reached object's shape, the selected candidate's own descriptor and the
prototype link at the end of that level. A key-only snapshot can use the existing own-key
index and synthesize indexed exotic keys from bounded metadata.
Read no property value referents, later levels' shapes or unrelated object records to prepare
enumeration. An ordinary descriptor projection needs only presence and Enumerable. Virtual
String and integer-indexed view properties derive both from the string length or view bounds
and the queried name. This projection does not materialize an indexed character, read a
buffer page, or invoke an accessor. Use the manifest's own descriptor flags for canonical
intrinsics.

Apply the inherited 65,536 own-key work cap to the number of keys at each reached object,
including excluded symbols and synthesized keys, and the inherited 256-level prototype limit
to the walk. Check the shape count from bounded metadata before collecting any keys.
A million values reachable through unrelated object references do not contribute to the walk.
An oversized prototype shape is irrelevant until a step reaches that level.

Keep one current snapshot per live for-in record, including consumed entries until retirement,
and at most 65,536 visited names per record. The latter uses the same count bound as an
own-key collection while accounting for the union across levels. The per-point string bound
comes from the inherited 65,536 code-unit limit and the canonical String Value tag.
A name costs exactly one tag byte plus two bytes per UTF-16 code unit. Cap the aggregate
canonical name bytes of all live loops in an activation at 16 MiB and count each logical
snapshot and visited occurrence once. This supplemental cap bounds the total even when many
individually legal names or nested loops occur. Bookkeeping and reverse-index duplicates
have separately bounded dimensions derived from the same counts and bytes.
Check count, size growth and arithmetic before retaining a name, materializing a list,
or staging an over-quota update. A candidate store read uses at most one bounded name
record as scratch before it counts toward retained state. Retain inherited frame, operand,
saved completion and combined-depth limits.

A well-formed shape or insertion that would exceed a work or state cap causes a resource
stop. Corrupt encodings, impossible stored dimensions or positions, missing required
points, incompatible references and inconsistent stored counters stop through the storage
or checkpoint failure path. Do not interpret them as absent properties or quota exhaustion.
Both kinds of stop roll back the delivery overlay without further guest execution.

## Durable enumeration state

Keep an independent, nonzero u64 enumeration identity per acquisition in the checkpoint
lineage. Allocate it monotonically in the delivery overlay using Allocation key
`script-for-in`, with the last assigned identity as a big-endian u64 and absence meaning
zero. Allocation exhaustion is a resource stop. A live cursor has exactly one
owner, either its active activation or one continuation slot. Share the cursor's durable
snapshot and visited points across successive ownership transfers, with no shared mutable
cursor between separate acquisitions.

In format 11, retain inherited async header forms at sites without for-in.
Otherwise use the inherited 105-byte base followed by big-endian u32 counts for for-of
records, pattern records, binding references and for-in records in that order (121 bytes).
The last count is nonzero. Derive all counts and the ordered loop subsequences from the
verifier before variable slot work.
All integers below are unsigned big-endian. Use these Execution points.

| Key prefix | Key suffix | Record |
| --- | --- | --- |
| `script-async-for-in/` | Continuation u64, slot u32 | Acquire offset u32, enumeration identity u64. Slots are outermost first among for-in records. |
| `script-for-in-cursor/` | Enumeration u64 | Acquire offset u32, owner tag u8 and owner payload, levels reached u32, snapshot count u32, next candidate index u32, snapshot name bytes u32, visited count u32, visited name bytes u32, then the current object as one canonical profile 11 Value. |
| `script-for-in-snapshot/` | Enumeration u64, level u32, index u32 | One canonical String Value. Indices start at zero in snapshot order. |
| `script-for-in-seen/` | Enumeration u64, canonical String Value | First visit index u32. The exact name bytes key membership. |
| `script-for-in-visit/` | Enumeration u64, first visit index u32 | One canonical String Value. This dense index enables bounded enumeration of deletion keys. |

Use owner tag 0 with no payload for an active cursor and tag 1 with a continuation u64
and slot u32 for a suspended cursor. An active-owned cursor may occur in an overlay only.
The current object has a bounded object Value encoding, including admitted canonical native
references. The frame slot is exactly 12 bytes. The cursor fixed prefix is 29 bytes for
an active owner or 41 bytes for a suspended owner; a read admits at most 41 bytes plus
the inherited continuation Value limit. Before entering the first level use zero for all counts and byte totals.
A live Await occurs only on a yielded path and therefore has from 1 through 256 levels
reached, a nonempty captured snapshot, a next candidate index from 1 through the
snapshot count, and at least one visited name. The next index can equal the count.
Each snapshot is immutable once taken. Write it once in index order for the current level.
Retire it at exhaustion before visiting a new level, or on leaving the loop.
The visited set grows by a paired membership and dense index put only when a present own
descriptor marks a name. Modifying a visited name has no effect on these points.
A step reads only its next candidate and probes only that name's membership and, if
needed, descriptor. It need not read previously processed names or validate the snapshot
against the current shape. Advance the cursor and update its counters in the same overlay
as the corresponding staged points.

Await preserves the verified mixed live-loop path, original scopes, saved completions,
pending transfers and partial target operands. Suspension during the RHS preserves only
already acquired loops. Capture stages the cursor's suspended owner, frame slot and frame
root together. The execution root retains the current object and private cursor. The
variable points belong to that cursor identity and need no individual entries in the frame.
On resume validate exact slot and cursor owner, verifier kind and acquire offset, current
object reference, next index, legal dimensions and the aggregate of the cursors' claimed
name bytes. Read only bounded slot and cursor records at that boundary. Reject aliases
between slots. Required name points are validated when touched, including canonical
length, index and membership consistency on the relevant path. A claimed total for a
name list must fall between its count and that count times the per-name maximum.
Subtracting its count from the claimed bytes must leave an even number of UTF-16 bytes.
For a present membership, validate its index against the visited count and its matching
dense index name with at most one additional bounded point read. The membership value
read is bounded to four bytes. No bulk reconstruction
or validation scan occurs on capture or restore.
Transfer the cursor ownership to the active frame in the same overlay update as removal of
the consumed frame points. A subsequent Await gives the frame a new continuation identity
and records the new owner on the same cursor. An injected rejection enters at the saved
Await and routes through the same combined path. Resume with the saved snapshot, current
descriptors and eventual current prototype link. Capture and restore make no guest calls.

On retirement, delete a snapshot by its exact level and index count without reloading
its names. When the loop exits, iterate the cursor's bounded dense visit index in order to
obtain the corresponding membership keys, validate each pair, and delete both points.
Delete the cursor and its root or live ownership in that same overlay. These cleanup
operations run once per retired snapshot or cursor, even on a guest-abrupt exit. An engine
stop during cleanup rolls back the whole delivery. A quiescent checkpoint can contain only
suspended cursors owned by pending frames, with every snapshot and visited point reachable
through such a cursor. Logical transfer preserves all of those owner edges and points
atomically under the existing compatibility and validation rules. Explicit checkpoint
export may copy its retained points once. It is separate from ordinary reopening and wake.

During explicit import of a complete logical image, verify the cursor and frame owner
edges, index domains, exact snapshot and visited byte totals, unique names within
each list, and agreement of both directions of every visited index.
Reject orphaned or duplicate private records before making an imported image available.
This administrative traversal of the supplied image is outside ordinary wake and
per-delivery fuel accounting.

## Schedule 11 debits

Charge the standard instruction debit for every new opcode. Apply inherited lexical,
binding and abrupt-dispatch charges. Null and undefined skip boxing and enumeration
charges. An object RHS has no boxing debit. A primitive pays the inherited primitive
boxing debit, including the captured UTF-16 surcharge for String, exactly once on
acquisition. Apply the same logical charges for allocated wrappers and private equivalent
representations. Storage strategy and cache state do not affect the totals.

For snapshot creation pay one credit before entering a level and one before reading or
synthesizing each own key, including symbols. Bound that key read by the corresponding
point format's one-name limit plus its fixed fields. For each String count its measured
canonical bytes against the quota before retaining it, then charge one per started group
of 64 UTF-16 code units before retaining it. Existing own-key order can be derived from
bounded key-only metadata. These debits cover ordering work and the indexed snapshot write.
Do not read descriptor values to order keys.

For a candidate pay one credit before reading the indexed snapshot point. Bound the
read by 131,073 bytes, validate the canonical String Value, then charge the measured
UTF-16 surcharge before retaining or using the name. This covers the membership probe
and, if marked visited, its paired puts. Charge one credit before checking an unvisited
candidate's own descriptor metadata and one credit before reading a prototype link.
Check a newly marked name's measured bytes against the visited and activation caps
before staging it. Pay one credit per snapshot index before deleting its point. For each
visited entry pay one credit before the bounded dense index read, then the measured
UTF-16 surcharge before issuing its paired membership validation and deletes. Fixed
cursor and ownership bookkeeping on these paths is covered by the corresponding
instruction or abrupt dispatch.

After inherited frame slots charge one credit per for-in slot and the inherited Value debit
for its current object before the fixed record work, outermost first, without a per-name
charge. This covers fixed frame linkage, cursor validation and owner transfer. Each delayed
point operation resumes in place with no repeated read, scan, surcharge or guest work.
A failed debit rolls back cursor points, continuation state and staged output with the
rest of the delivery.

## Acceptance gates

| Probe | Required observation |
| --- | --- |
| Mix own numeric and ordinary string names, numeric-looking non-indices, symbols, accessors, and multiple prototype levels with enumerable and nonenumerable duplicates. Cover Array, String, TypedArray, function and intrinsic descriptors. | Own order precedes prototype order. Keys are exact strings, symbols are absent, hidden own keys shadow, and no enumerated accessor is invoked. |
| Delete an unprocessed own key also present on a prototype, add a new own key after snapshot, add a key on a future prototype, change Enumerable on an unprocessed name and recreate a processed name. | Use the current descriptor and the original snapshot order at each reached level. The deleted own key can appear through its prototype. Already visited names never yield again. |
| Use null, undefined, a comma RHS with observable expressions, and a lexical TDZ reference. Cover a closure created on the RHS and let and const closures from two iterations, var shared cells, a declaration pattern, and computed member assignment with a throwing setter. | Nullish iteration skips all target work. RHS runs once. The temporary scope, fresh iteration cells, var instantiation and assignment order follow source rules. |
| Mix labelled for-in and for-of under try/finally, with transfers across both kinds and a finally that replaces a transfer. Inspect internal completion after normal exhaustion, empty continue, and break. | Scope and V unwinding follow lexical order. Only the relevant for-of or binding iterator closes. |
| Suspend in target evaluation and in a body finally with a pending transfer. Mutate the current descriptor and a later level after publication, reopen, and exercise fulfillment and rejection. | Scope and state identities survive. The old snapshot and live descriptors determine the next key. No RHS, key evaluation or body work replays. Compare Memory, SQLite and browser logical transfer. |
| Corrupt opcodes, branches, headers, slot order, name bounds or object references. Delay a relevant point read and fail fuel before a descriptor probe or during restore. Attach a million accessible but unrelated values and break after one yield. | Verification rejects invalid code. Resume rejects invalid fixed frame and cursor metadata before guest execution. A malformed name point fails before the first operation that needs it. Explicit logical import checks the complete image. Retry after fuel failure uses the original committed frontier. Unrelated values cause no enumeration reads or debits. |
| Enumerate one null-prototype object's N short keys, await after every yield and reopen before each fulfillment. Repeat for 2N, and compare with uninterrupted controls. Trace point reads, writes, deletions and work credits, including rolled-back retries and final cleanup. | Snapshot creation scans and writes each name once; a wake touches only fixed frame/cursor records and the next candidate, membership and descriptor points. Cumulative enumeration reads, writes, deletes and debits grow linearly for each complete run, with rollback attempts counted separately. Report the one-time creation and retirement work separately so it cannot conceal per-wake scans, replay or rewrites. |
| Run strict pinned Test262 `head-decl-expr.js`, `head-expr-expr.js`, `head-lhs-member.js`, `head-const-bound-names-in-stmt.js`, `head-lhs-non-asnmt-trgt.js` and `order-enumerable-shadowed.js` in `test/language/statements/for-in/`. | The four positive cases pass unchanged. Certify the negative cases in parse phase without running the harness. |
| Run the strict pinned [ordinary property descriptor case][descriptor] with [propertyHelper.js][helper]. | The official include and case body run unchanged, including the helper's `for (var x in obj)` with its early break. If inherited harness dependencies prevent reaching the loop, report that failure independently and exercise the early-break path in a focused runtime fixture. |

Passing a focused selection leaves the release corpus and denominator governed by the
[Test262 contract](../nodes/test262.md). Report remaining unsupported harness or guest
features under their existing dispositions. The helper captures uncurried primordials at
startup using, among other dependencies, Function.prototype.bind. Profile 11 inherits the
profile 10 manifest, so missing helper prerequisites remain independent gaps. The Promise
prototype descriptor cases that expect mutable primordials are also distinct from the
helper probe on an ordinary guest object.

[loop]: https://262.ecma-international.org/16.0/#sec-for-in-and-for-of-statements
[enumerate]: https://262.ecma-international.org/16.0/#sec-enumerate-object-properties
[cursor]: https://262.ecma-international.org/16.0/#sec-for-in-iterator-objects
[descriptor]: https://github.com/tc39/test262/blob/380d42b73e4b386bdd4364655ca130b03c3ba735/test/built-ins/Object/defineProperty/15.2.3.6-4-58.js
[helper]: https://github.com/tc39/test262/blob/380d42b73e4b386bdd4364655ca130b03c3ba735/harness/propertyHelper.js
