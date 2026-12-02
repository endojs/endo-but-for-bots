---
id: script-exceptions
kind: registry
target: rust
depends: [language, aot, heap, meter, turn, promise-jobs, promise-codec, switch-plan]
affects: [LANG-PROFILE-1, LANG-COMPLETION-1, LANG-ASYNC-1, AOT-LOWERING-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, TURN-EFFECT-1, TURN-QUIESCENCE-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1]
---

# Protected regions and abrupt completion

This provisional extension follows ECMAScript 2025
[Completion Records and UpdateEmpty](https://tc39.es/ecma262/2025/#sec-completion-record-specification-type),
[statement lists](https://tc39.es/ecma262/2025/#sec-block-runtime-semantics-evaluation),
[iteration statements](https://tc39.es/ecma262/2025/#sec-iteration-statements),
[try statements](https://tc39.es/ecma262/2025/#sec-try-statement), and
[Await](https://tc39.es/ecma262/2025/#await).
It extends the [Script wire](script-wire.md) and [persistent async](script-async.md) registries.
ECMAScript controls guest semantics. The profile, table and record assignments below are PigIron
engineering choices and require implementation and conformance evidence before release.

## Compiler boundary

Admit `try` with a catch clause, a finally clause, or both, including nested regions.
Every clause body is a Block. A catch may omit its parameter or use one strict BindingIdentifier.
Validate the whole source, including unreachable clauses and statements, before publishing an
artifact. Reject missing clauses, invalid identifiers, catch names `eval` and `arguments`, and a
catch parameter appearing among the body Block's LexicallyDeclaredNames or VarDeclaredNames.
An inner Block may shadow the parameter. The inherited grammar parameters apply, including Await
and Return, and parser context restarts at nested function boundaries.
The separate catch environment holds one initialized, mutable binding for the exact thrown value.
The catch Block then establishes its usual lexical environment and TDZ. With optional catch
binding the catch Block runs directly under the surrounding environment.
Nested closures capture the actual catch cell. Every exit restores the surrounding lexical path.

Admit unlabelled break in the nearest loop or switch, and unlabelled continue in the nearest
iteration statement, including through a switch. Reject either without its required enclosing
statement in the same function. While continues to its test, do/while to its trailing test,
and classic for to its per-iteration environment and update path. A continue in classic for
copies the per-iteration lexical cells at the usual boundary before running the update.
Break heads to the construct's normal scope-exit path. Catch binding patterns, Annex B rules,
labelled statements and transfers, var declarations, and iterable loop heads remain deferred.
A valid source requiring a deferred form fails admission.

Lower a try as three contiguous phases in source order, omitting absent phases.
Each begins with a dedicated entry opcode and normally leaves through its phase end opcode.
Emit an end opcode even when the body has no normal path.
The compiler records region extents, catch binding, and control destinations as instruction
indices, then relocates them to function-relative byte offsets when serializing.
Resolve break and continue to explicit destinations while compiling their enclosing constructs.
Early errors and the source-dependent selection of nearest constructs belong to the trusted
compiler. Independent verification establishes bounds, structural legality and stack effects.
It need not reconstruct source grammar from bytecode.

## Guest completion and VM routing

A Completion has a kind, an optional guest Value, and a target for Break or Continue.
Empty differs from present `undefined`. Return and Throw always have a present value.
A return without an expression evaluates to present undefined.
The current statement completion and saved statement-list values remain the state described in
[Script lowering](script-instructions.md). They carry normal results and supply UpdateEmpty as
abrupt break and continue leave lists. Merge innermost to outermost and keep the first present
value. An unlabelled break or continue starts Empty and receives the current list value, then
the saved values of lists that it exits, in that order. If the lowering must supply undefined
at a statement boundary, it does so before this transfer reaches the enclosing list.
In particular, an if branch establishes its own undefined completion baseline.
A switch or loop takes a present value from a targeted transfer as its new accumulated value.
An Empty transfer retains its accumulator. Break exits and continue proceeds with that value.
Save these accumulators using the existing saved completion slots. Start loops and switches
with a present undefined accumulator. Keep a loop accumulator separate from evaluation of
its test and update.

EnterTry pushes the surrounding statement completion and records the lexical path, operand
height and saved-completion depth immediately after that push as the base for the region.
Set the current completion to Empty. Every phase begins and normally ends at the region
base, with the catch parameter scope additionally live during the catch body.
At a phase exit trim to the region base. For Break or Continue, first apply UpdateEmpty using
the saved statement-list slots discarded by the trim, excluding the surrounding completion
saved by EnterTry. Return and Throw keep their own values. Retained stack prefixes remain
intact. A catch handler receives only a Throw leaving the try phase. Restore the base,
initialize the catch parameter if present, and start the catch body with Empty.
A throw leaving catch never re-enters that catch.

If a try or catch phase exits without selecting a catch, route the resulting Completion to
finally if present. Store that Completion in a pending slot for this region and evaluate
finally with its own Empty current completion. Normal exit of finally discards the finally
body's value and recovers the pending Completion. Abrupt exit of finally discards the pending
Completion and uses the new abrupt result. An abrupt transfer to a handler or target within the
same finally phase leaves its pending Completion intact. Nested finally phases own distinct
pending slots and consume them innermost first.
On the ultimate exit from the region, apply UpdateEmpty with present undefined and discard
the surrounding completion saved by EnterTry. Normal exit writes the resulting value as
the current completion and goes to the region's end offset. For an abrupt exit resume
routing with the active parent region and the amended Completion.

Routing examines innermost active phases first. Break and Continue cross only phases that
do not contain their destination. After crossing them, unwind lexical scopes, operands and
saved statement completions to the verified destination layout, applying UpdateEmpty to
the exited statement lists. At the destination, merge the result into the designated
construct accumulator, including the retained current accumulator when the layout designates
the current completion. Return and Throw always leave the current activation unless a
handler intercepts the throw. A synchronous callee's guest throw reaches its caller at the
original Call or Construct instruction with that opcode's input group consumed.
Apply the same rule to guest throws from property operations, coercions, intrinsic operations
or host linkage that explicitly returns a guest throw. Keep guest-side effects performed
before a caught throw in the delivery overlay. Async body exit rejects on uncaught Throw and
resolves on Return through the existing result capability.
An uncaught Script throw retains the existing Script boundary behavior.
Fuel exhaustion, quotas, invalid artifacts or checkpoints, and storage or host infrastructure
failures use the engine failure channel. They enter neither catch nor finally and do not
settle async result Promises. Abort the failed delivery under the existing rollback contract.

## Portable encoding and verification

Assign `strict-exception-slice-v1` wire version 1, profile ID 4, Script goal 1, required
feature mask 15, checkpoint format 4, and work schedule `pigiron-script-work-4`.
Use the existing four-section framing, async function metadata, and inherited opcode assignments.
The exact tuple controls the extension. All multibyte artifact fields below are little-endian.
After each function record's parameter indices, write a u32 region count followed by that many
28-byte records, then a u32 transfer destination count followed by that many 20-byte records.
An empty table has count zero. Earlier profiles retain their existing bytes and behavior.

Each region record contains seven u32 fields in order. These are try entry, catch entry,
finally entry, region end, catch binding, parent region, and reserved zero.
The entries and end are function-relative offsets. The half-open phases start at the respective
entries and end at the next present entry or region end. Absent catch or finally entries and
the root parent use `0xffffffff`. The binding is zero for no parameter and otherwise one plus
a string constant index. Count it as a constant use and apply strict binding-identifier checks.
Require at least one handler. The end points to the first ordinary instruction after all phases.
Records are sorted by increasing try entry, and parent indices denote the immediately enclosing
region. A child lies entirely inside one parent phase. Siblings have disjoint extents.

Each destination record contains five u32 fields in order. These are the destination offset,
innermost retained lexical scope entry offset, retained operand depth, retained saved completion
depth, and accumulator selector. The scope entry is an EnterScope or a binding CatchEntry.
The accumulator selector is `0xffffffff` for the current completion and otherwise the zero-based
index of a retained saved completion slot. Sort destinations by increasing offset.
Each offset names a distinct ReceiveTransfer naming its own table index.

| Hex | Instruction | Immediate | Meaning |
| --- | --- | --- | --- |
| 36 | EnterTry | Region index u32 | Save the surrounding completion and open the try phase. |
| 37 | CatchEntry | Region index u32 | Enter by guest Throw dispatch and establish the verified catch binding when present. |
| 38 | FinallyEntry | Region index u32 | Enter by region dispatch with a pending Completion. |
| 39 | EndPhase | Region index u32 | Finish the current phase normally and apply its exit rules. |
| 3a | Break | Destination index u32 | Carry a Break Completion to the verified sink. |
| 3b | Continue | Destination index u32 | Carry a Continue Completion to the verified sink. |
| 3c | ReceiveTransfer | Destination index u32, kind u8 | Mark the verified sink. Kind 0 is Break, kind 1 Continue. Ordinary entry retains the accumulator. Abrupt entry merges its transfer value before continuing. |
| 3d | Nop | None | Ordinary landing instruction when a label would otherwise target a phase entry. |

ReturnFunction and Throw keep their operands and encodings. Under this profile they use
region routing before activation exit. ReturnScript remains the ordinary Script terminator.

Before executing, perform a structural pass over all bytes, including unreachable instructions.
Reject noncanonical flags, index encodings or ordering, invalid ranges, duplicate or crossing
regions, wrong parents, wrong entry opcodes, phase ends that do not match their record and
phase, and mismatched destinations and transfer kinds. Each phase has exactly one EndPhase
at its final instruction boundary. A phase may contain child phases with their own ends.
Reject explicit branches into any phase entry, and any ordinary edge crossing a phase boundary
except sequential entry at EnterTry. Use a Nop in the surrounding phase for a branch that
would otherwise target EnterTry. Reject unmatched entry and end opcodes and ReturnScript
inside any phase.
A transfer target's phase path must equal or be a prefix of the originating phase path and
the target cannot itself be a phase entry or EndPhase. All transfer edges stay within the
function. Structural constraints apply even if the corresponding source or target is unreachable.

Verify reachable control flow from each function prologue. Track the exact lexical opener path,
operand height, saved completion depth, active region bases and phases, and the kind and target
of each live pending Completion. Different pending vectors may reach the same instruction in
the same structural state. At each join require the same operand, lexical and saved slot layout
and region bases. Track pending vectors as a bounded relation so that verification of a saved
site can reject a combination not generated by any verified edge. A pending vector identifies
the ordered enclosing finally phases and the possible kind and target pair in each.
Verify normal, abrupt and implicit exception edges, including any instruction with guest
callbacks or a guest-visible runtime error. For a callback throw, use the opcode's verified
state after removing its inputs and before adding any outputs. For a throwing Await, use the
after-pop state. Any opcode inside a phase must preserve its verified base prefixes.
Require transfers to retain only prefixes of the active lexical, operand and completion
layouts, with the exact named scope path at the destination and a valid accumulator.
The target kind and slot come from the verified destination descriptor. Validate fallthrough
and the resulting state on every dispatch, trim or reissue.

Use existing artifact and frame limits. Region and destination counts each cannot exceed
the instruction count. Cap active region depth at 256. Cap reachable abstract states per
artifact at 1,048,576, counting the distinct instruction and pending vector combinations,
and bound each state's outgoing edges by the opcode's normal and guest-Throw possibilities.
Stop verification with a bounds failure before exceeding these limits. Loaders derive the
resume map and trim layouts from verified artifacts. No host-supplied frame chooses a handler.

## Persistent frame extension

Use format 4 with the async header's existing 101-byte prefix and append one big-endian
u32 pending count. Leave other async keys and slot encodings intact. The active phase path
and each region's trim layout are derived from the verified Await site. Save one point record
per live finally slot in the Execution space, key ASCII `script-async-pending/` followed by
the big-endian u64 continuation identity and big-endian u32 slot index, outermost first.
The record contains region index u32, kind u8 (0 Normal, 1 Return, 2 Throw, 3 Break, 4 Continue),
target u32, then the existing optional Value encoding. Fields are big-endian.
The target is the verified destination index for Break or Continue and `0xffffffff` otherwise.
Return and Throw require present Values. Other kinds can carry Empty until UpdateEmpty applies.
No target offset or trim depth comes from persisted frame data.

Validate the exact count, phase identity, kind, target and canonical Value forms against the
reachable Await site's verified pending relation and existing frame bounds before resuming.
The execution root retains pending Values and their original identities alongside ordinary frame
values and lexical cells. Stage their creation, ownership and deletion atomically with the
existing frame, reaction, root and FIFO changes. Pop consumes the continuation once, including
its pending slots. On resuspension use a new continuation and copy the current verified pending
state into its records. Fulfillment resumes at the successor with a pushed value. Rejection
routes Throw at the saved site, including through any nested catch or finally. A synchronous
exception produced by preparing Await uses the same site, before registration.
A completed job exposes output only through explicit syscalls and ordinary Promise effects.
Restore requires no source compilation, handler scan across persisted frames or stack reconstruction
from guest objects.

Retain readers for older tuples and select format 4 for fresh lineages.
Recompile admitted source for profile 4 before establishing profile 4 grants.
Cross-format migration is separate work. A future migration needs verified replacements for
retained closure code references and an explicit mapping for every live saved Await, including
its locals, operands, result capability and owner. Reject mixed tuples and implicit upgrades.

## Metering

Schedule 4 inherits schedule 3. Charge new opcodes at the standard instruction debit.
Charge one credit before each abrupt dispatch step, including examining an active region or
selecting a terminal activation or transfer sink. Charge one per discarded lexical, operand or
saved completion slot before processing it, innermost or topmost first in that order.
Entering, reissuing or discarding a pending slot costs one credit before changing the slot.
Charge the usual scope and cell allocation debits for catch bindings.
At async capture and restore process pending slots outermost first after the existing frame
fields, charging one per slot including Empty and the inherited surcharge for present strings.
Bound the pending count before reading variable slots. Owner transfer still needs only a header
read. Apply the same debits on cold and warm paths. Fuel or resource failure during routing,
capture or restore aborts the delivery and all staged effects, including a pending frame's
consumption. Retrying the input starts from the prior checkpoint with the original authority.

## Conformance vectors

`out(n)` is the retained strict helper that invokes the explicitly endowed byte-out syscall
with `new Uint8Array([n])`. Check only published syscall payloads for guest observations,
including booleans by emitting distinct bytes. The separately identified internal Script check
inspects VM completions that have no delivery representation. Test changes of output order as well as missing
or extra output. Admission and engine failure checks additionally inspect their documented
boundary outcomes and publication state.

| Case | Guest source or setup | Expected published bytes or boundary result |
| --- | --- | --- |
| Normal and catch | `let x = {}; try { out(1); throw x; } catch (e) { out(e === x ? 2 : 99); e = 0; } finally { out(3); } out(4);` | 1, 2, 3, 4. |
| Catch scope and escaping throw | `let e = 1; let f; try { try { throw 2; } catch (e) { f = function () { return e; }; e = 3; throw 4; } finally { out(e); } } catch { out(f()); } out(e);` | 1, 3, 1. |
| Return precedence | `function f() { try { return 2; } finally { out(1); 99; } } function g() { try { return 99; } finally { return 3; } } out(f()); out(g());` | 1, 2, 3. |
| Loop transfers | `for (let i = 0; i < 3; i = i + 1) { try { switch (i) { case 0: continue; } if (i === 1) break; out(99); } finally { out(i + 1); } } out(3);` | 1, 2, 3. Continue skips the switch exit continuation and runs the for update, then break exits the loop. |
| Local transfer in finally | `function f() { try { return 3; } finally { while (true) { out(1); break; } out(2); } } out(f());` | 1, 2, 3. The local break preserves the pending Return. |
| Abrupt replacement | `function f() { while (true) { try { return 99; } finally { break; } } return 1; } function g() { try { throw 99; } finally { throw 2; } } out(f()); try { g(); } catch (x) { out(x); }` | 1, 2. |
| Guest runtime throw | `try { null.x; } catch { out(1); } finally { out(2); }` | 1, 2. |
| Script completion | Use the internal VM check boundary to evaluate `7; try {} finally { 99; }` and `try { 2; } finally { 99; }` in separate Scripts. | Internal normal completions are present undefined and Number 2, respectively. Neither exposes a completion through delivery or stages a syscall. |
| Pending Return | Retain resolve and reject for a pending Promise `p`. Run `async function f() { try { return 4; } finally { out(1); await p; out(2); } } f().then(out, out); out(3);` and publish. Reopen offline and call resolve(7) or reject(7) in separate copies. | Initial 1, 3. Fulfillment appends 2, 4. Rejection appends 7. Repeat across native/browser and compare exact fuel, preserving results with delayed cold reads. |
| Pending Throw and local handling | With the same fixture use `async function f() { try { throw 5; } finally { try { await p; } catch (e) { out(e); } out(2); } } f().then(out, out);` and reopen before rejecting p with 7. Also run the fulfilled branch. | Initial empty. Reject appends 7, 2, 5. Fulfill appends 2, 5. |
| Saved loop transfers | Use the pending fixture with `async function f() { for (let i = 0; i < 2; i = i + 1) { try { if (i === 0) continue; break; } finally { await p; out(i + 1); } } return 3; } f().then(out, out);` and reopen before fulfilling p. In a second run reopen before rejecting p with 7. | Initial empty. Fulfill appends 1, 2, 3. The first saved Continue retains the for update path, and a later Await saves Break. Reject appends 7. |
| Early errors | Try `try {}`, `try {} catch (eval) {}`, `try {} catch (x) { let x; }`, and `while (false) { function f() { continue; } }`. Compile `try {} catch (x) { { let x; } }` as a positive control. | Each negative fails admission with no grant or syscalls. The positive admits. |
| Malformed artifact | Independently corrupt a parent index, phase extent, handler entry, ordinary edge bypassing finally, transfer kind, target layout and reachable Await successor. Try an earlier tuple with exception bytes. | Reject each before guest execution and leave grants unchanged. |
| Malformed frame | Mutate a pending slot's kind to a kind impossible at that Await, its region or destination index to another verified index, its count, or its Value encoding. | Reopen may defer validation to use. Resume fails before resumed guest work and releases no syscalls. |
| Engine rollback | In a separately published pending-frame fixture, lower the delivery budget below a pending restore debit, then below a discharge debit after finally has staged output. Also exhaust fuel inside a synchronous try with catch/finally sentinels. Retry with the control budget. | Failed deliveries publish nothing and preserve prior checkpoint authority, frame and input frontier. On retry only control syscalls appear in order, once. Engine failure enters neither handler. |

## Implementation handoffs

The compiler owns strict syntax, lexical early errors, source-specific admission, region assembly
and loop destination placement. The verifier owns the independent decoding and control-flow
proof, and exports verified phase layouts and Await state. The VM owns concrete guest completion
and unwind on these verified layouts, including guest throws crossing call boundaries.
The execution codec owns bounded point records, identity retention, slot validation and atomic
ownership changes using the existing async lifetime. An independent check writer exercises
source, artifact mutations, suspended state, rollback and native/browser parity using this
registry and the pinned ECMAScript semantics.
