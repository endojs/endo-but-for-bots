---
id: script-derived-class-abi
kind: registry
target: rust
depends: [derived-classes, script-derived-classes, script-base-class-abi, script-new-target, script-object-methods, script-spread, script-wire-evolution, heap-point-records, checkpoint-store, fuel, ses-compartment-construction]
affects: [DERIVEDCLASS-HERITAGE-1, DERIVEDCLASS-SUPER-1, DERIVEDCLASS-RECEIVER-1, DERIVEDCLASS-NATIVE-1, DERIVEDCLASS-VERIFY-1, DERIVEDCLASS-RECOVER-1, DERIVEDCLASS-COMPAT-1, DERIVEDCLASS-METER-1, DERIVEDCLASS-QUAL-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Public derived class ABI

## Compatibility

| Profile | Wire | Goal | Reserved | Checkpoint | Delivery schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- | --- |
| 34, DerivedClasses34 | 2 | 1 | 0 | `34` | `pigiron-script-work-34` | `locked-realm-bootstrap-v15` |
| 34 with retained consumer delivery | 2 | 1 | 0 | `34+consumer-invoke-1` | `pigiron-script-work-34+consumer-invoke-1` | `locked-realm-bootstrap-v15` |

Select the exact registered tuple before decoding artifacts or points on admission,
ordinary reopen and explicit transfer.
Keep the four body sections and all other wire-2 framing, Code and source identities,
home grants, canonical re-encoding and earlier flags and opcodes.
The retained consumer codec and invocation tariff inherit their profile 33 rules.
The only profile 34 allocations are the roles, instructions and point families below.
An earlier reader rejects profile 34 before decoding its body or heap.
New readers preserve older tuples, including exact bytes and schedules.

## Function roles

Bit 15 (`0x8000`) modifies the existing function flags.
Both derived constructor roles have the same structural and callable constraints as
their corresponding base roles, except for their flag and creation instruction.
The synthetic role retains the exact default base body, depth and record layout.
Dispatch uses the synthetic algorithm instead of interpreting that body.

| Set bits 11–15 | Role | Authorized creation |
| --- | --- | --- |
| `0x8800` | Explicit derived constructor | DerivedClassBegin |
| `0x9000` | Synthetic default derived constructor | DerivedClassBegin |
| `0x8000` or `0xc000` | Arrow capturing a derived receiver binding | MakeFunction or ObjectLiteralMakeNamed |

The third row requires a valid ordinary or async arrow flag combination.
It allows the existing lexical home flag and independent bit 14 for `new.target`.
All other uses of bit 15 are invalid.
Keep the profile 32 class member role for both kinds of class.
Each class constructor and each member has exactly one defining instruction across
the complete program.
ClassBegin continues to accept exclusively base roles.

For an arrow, bit 15 is required exactly when that function uses This, a
SuperReceiverBegin, a SuperCallBegin or a creation edge forwarding bit 15 through
its lexical derived constructor context.
Find the actual lexical owner using every arrow creation site, including sites in
unreachable code and formals.
An arrow carrying bit 15 has a single creation site.
The chain of arrows that uses or forwards the derived binding must end at one
explicit derived constructor.
Reject cycles, missing owners and ambiguous creation sites.
An unflagged arrow can still forward or load `new.target` under profile 33.
It cannot execute an unflagged This when its actual lexical owner is derived.
A nested non-arrow resets the receiver and SuperCall context independently of the
scope capture chain and the other lexical flags.
Class heritage and computed keys run in their enclosing function's context.
Derive homes under the inherited method and arrow proofs and require the exact
constructor home for any derived arrow requiring one.
A super property user or its forwarding arrow may need both home and binding.
A This-only or SuperCall-only arrow needs the binding even with no home flag.

## Instructions and private flow

All immediates are u32 little-endian except name and spread modes.
Offsets address instruction boundaries relative to the owning function's code start.
All existing name and key operands retain their encodings.

| Byte | Instruction and immediate fields | Normal result |
| --- | --- | --- |
| `76` | DerivedClassBegin: end offset, constructor entry, binding String reference, u8 name mode, inferred String reference, heritage commit offset | Create only the class scope and preformation role. |
| `77` | DerivedClassHeritage, no immediate | Consume the single heritage Value and advance the builder to formed, ordinal zero. |
| `78` | SuperCallBegin: finish offset | Read the active constructor's current parent into one private operand. |
| `79` | SuperCall: argument count | Consume the private operand and the indicated ordinary arguments, then construct and bind. Push the object result. |
| `7a` | SuperReceiverBegin: matching SuperReference offset | Check the receiver binding and protect the resulting receiver before key evaluation. |

Extend the existing SpreadBegin mode byte with mode 3 for SuperCall.
This mode requires the SuperCall role directly below the new spread arguments and
requires the declared SuperCall finish to be its matching SpreadEnd.
Place that SpreadBegin immediately after SuperCallBegin with no other ingress.
Inherit spread argument append, iterator behavior, limits and accounting.
SpreadHoles is invalid for this mode.
SpreadEnd detaches this argument list and performs the same dispatch and bind as
SuperCall without intermediate guest construction, call or rest-array instructions.
The effective new target is immutable and travels with the binding context.
Verifying and restoring a SuperCall snapshot needs only the captured superclass
operand and the owner site, not another effective target operand.

In DerivedClassBegin apply inherited ClassBegin name validation, owner-key protection
and scope entry.
Delay conversion of the chosen inferred name into the function's name until formation.
The only active state before DerivedClassHeritage is the fresh class scope and
preformation role.
On a successful heritage commit, Get the superclass's prototype and validate it as
required by the semantics registry.
Allocate the class objects exactly once, with the selected parents, retaining all
base descriptor, closure and home rules.
Once formed, ClassKey, ClassMethod and ClassEnd use inherited builder mechanics.
Nested classes and object literal keys can execute during heritage.
The current class's own computed names execute only in the formed phase.
DerivedClassHeritage consumes exactly one ordinary Value above the original floor.
It is an authorized consumer only for its designated innermost opener.
ClassMethod and ClassEnd require the formed stage.
A preformation abrupt exit drops only its scope and private role.
A formed abrupt exit uses the inherited abandoned lifecycle.
Normal ClassEnd initializes the name and moves the companion to complete.
For mode 2 preserve the parent literal and pending key for the immediate uniquely
entered ObjectLiteralDefineComputed after ClassEnd.

SuperCallBegin and both forms of its matching consumer require an explicit derived
constructor or a proven derived arrow.
Snapshot the current constructor parent before argument evaluation even when it is
nonconstructible.
Plain SuperCall expects exactly its protected snapshot followed by the immediate
argument count, which must obey existing Construct bounds.
SuperCall may consume only the snapshot it owns.
Validate IsConstructor after argument effects, perform the profile 33 dispatch
using the binding's effective target, then check and initialize the binding.
A guest throw before that bind keeps the binding in whatever state reentrant guest
execution has already established.
The default derived path has no SuperCall bytecode or binding.
It reads and checks its current parent and forwards the existing argument slice
with the effective target.

Inside a derived receiver context, This reads the receiver binding as an ordinary
operation.
A SuperReference requires the exact receiver protected by a matching
SuperReceiverBegin before key evaluation, including a dot-key load.
SuperReference then snapshots the home prototype under inherited rules.
In the derived context the reference occupies receiver, base and key slots and
retains its receiver for the inherited super operations.
Make call, Get, Set, delete, compound, and loop-head paths consume exactly the
matching extended suffix; modes and canonicality remain unchanged.
The SuperHeadBegin protected yield must sit below that receiver for mode 1.
An early receiver failure uses the inherited abrupt head cleanup.
The receiver operand is redundant with the initialized binding and must compare
identically to it when restoring.
Other receiver contexts continue to use the original two-slot super reference.

Build a structural map over all decoded code before reachability analysis.
Record nested class stage intervals, SuperCall snapshot intervals and super
receiver preparation intervals, with the exact producing and consuming sites.
Reject malformed immediate or reserved fields, mismatched opener/finish, duplicate or
overlapping owners other than proper nesting, absent or multiple formation commits,
forged role creation, and branch ingress crossing an owner or a phase boundary.
A branch can reach a whole expression opener or bypass a whole expression from
outside.
Require sequential entry at each finish, commit, and reference consumer
where the inherited interval proof requires it.
Within a live phase check exact private role identities, scope and operand floors
at all reachable joins and inherited protected entries.
Preserve parent private roles during nested evaluation.
Reject ordinary reads, writes or peeks through a protected floor.
Reject jumps which repeat, bypass or substitute any stage or consume a differently
owned suffix, including in dead code.
Validate all structural role, scope and ingress constraints in dead code as well as
reachable code.
Abrupt paths unwind private roles at their actual protected boundaries, including
failed key coercion, spread iterator close and rejected Await.
Keep the existing 1,024 operand slots and 256 combined protected and private
region count.
Count each additional live SuperCall or receiver/reference role once against the
combined region count and every saved Value slot against operand depth.
Each derived class takes the existing one class slot in either stage.

## Persisted class and receiver state

Keep all inherited class records for formed derived class state.
The existing constructor companion's defining site can point to DerivedClassBegin
and its verified entry must have the matching derived role.
Use the same frame header counts as profile 33 for class slots.
Reserve exact one-byte Heap object metadata `1c` for an explicit derived
activation parameter scope. This internal kind projects to Ordinary wherever
the inherited scope validator requires it, and cannot be allocated by an ordinary
object or scope instruction. The frontier and address space stay unchanged.
Each such scope has exactly one receiver-binding point in addition to its ordinary
formal, arguments and other lexical cells. The scope tag and receiver-binding initialization
are atomic with the scope allocation and inherited cells. Earlier profiles reject
this tag and every new point family. The inherited metadata byte `1b`
continues to identify a Promise combinator object. Transfer a checkpoint holding
both kinds and verify that each retains its original brand after reopening.
Add the following Execution points, with literal ASCII prefixes.
All integer fields are big-endian. Identities are nonzero.

| Prefix | Key suffix | Value in field order |
| --- | --- | --- |
| `script-derived-heritage/` | suspension kind u8, suspension ID u64, class slot u32 | class scope ObjectId, DerivedClassBegin offset u32. Exactly 12 bytes. |
| `script-derived-heritage-owner/` | class scope ObjectId | suspension kind u8, suspension ID u64, class slot u32. Exactly 13 bytes. |
| `script-derived-binding/` | constructor activation parameter-scope ObjectId | active constructor ObjectId, canonical effective-target Value, state u8, followed by a single canonical receiver Value in state 1. |
| `script-derived-arrow/` | arrow closure ObjectId | activation parameter-scope ObjectId. Exactly eight bytes. |

State 0 denotes uninitialized and has no receiver suffix. State 1 denotes initialized.
Only Object references and admitted native object identities can be initialized
receivers. The effective target must be an authenticated constructor.
Reject unknown states, trailing bytes and noncanonical Value encodings.
Use the inherited 130-byte maximum for each object-only Value, giving a
269-byte binding point limit (8 + 130 + 1 + 130).
Apply the existing object and enrolled endowment checks and the strict bound on
each selected point before decoding or allocating.

A verified saved class slot selects the preformation or formed point family.
Require the exact stage, scope, opener and owner in the selected frame.
The preformation scope is the one at that verified lexical position and its named
cell is immutable and uninitialized.
It has no constructor companion, and no ClassMethod progress.
Never repeat already executed heritage instructions or recompute a selected
parent during restore.
When a frame is consumed, replaced or closed, remove both old forward and reverse
points with the inherited saved frame mutation.
Explicit transfer checks both directions, rejects a slot with both families,
and cross-checks every scope, constructor, slot, owner and lifecycle.
The selected path needs neither a namespace scan nor method enumeration.

An explicit derived invocation creates one binding keyed by its unique parameter
scope before formal initializers, using that scope's existing allocation.
The initial binding contains its exact active constructor and its authenticated
effective target.
The frame records the scope identity and keeps the target and constructor immutable.
A derived arrow has no inherited scalar lexical-this point.
An unflagged arrow uses the unchanged inherited capture scheme, storing undefined
when the immediate context has the derived binding and no scalar receiver.
This undefined is unobservable under the lexical proof.
An independently flagged `new.target` arrow still uses the profile 33 point.
When both captures exist, the target Value must agree with the binding's target.
Both arrow types retain any required method home and ordinary closure metadata.

Capture the binding identity before exposing a flagged arrow.
At nested creation forward the same identity.
Both selected entry and resume read the binding pointer and one binding record to
validate the immutable root, scope and target. Keep the verified immutable fields
for that activation. A new receiver evaluation reads the binding once, and a bind
reads it once after construction returns, then writes only on the state-0 path.
Reuse the restored binding record to check the receiver of any live saved
reference, without a point read for each reference.
At selected call or async resume validate the arrow, its exact Code and owner
site, and its binding pointer.
Require the active constructor's verified explicit derived role, and its Code,
defining compartment and lexical entry to match the verified root of the arrow
chain. Validate the active constructor's inherited class authority.
The activation parameter scope must occur in the arrow's materialized capture
list directly after the active constructor's closure captures, which must match
that list's prefix exactly.
Each arrow therefore authenticates the actual activation scope, including later
arrows made by a resumed arrow. Neither the effective target nor a public
prototype authenticates the scope.
Require the scope's tagged identity to precede the arrow and follow the active
constructor. Require valid same-activation references and frontiers independently
of whether the constructor's public prototype chain has changed.
No inherited scalar lexical-this restoration is performed for a flagged arrow.
Use the verified callee and restore the shared binding before guest work or the
handling of an injected completion. The inherited saved scalar receiver slot for
a flagged async arrow is canonically undefined.

A binding's status is mutable only at successful BindThisValue. A cached status
cannot survive potential reentrant guest work across a load or bind.
Read the current state after successful superclass return, and change 0 to 1
once with the exact returned object. A second bind is a guest ReferenceError.
Preserve the shared state after constructor success, guest abrupt completion or
object replacement. Complete returns after inherited unwinding.
An object result wins without reading the binding, undefined reads it, and any
other return Value throws TypeError. Propagate a completed guest throw.

Root the binding from its activation scope and flagged closures, and its active
constructor, target and initialized receiver from the binding.
Binding attachment and all updates share the inherited delivery overlay.
No cleanup on constructor return removes a scope or binding still reachable.
Resolve a closure's Code grant in its defining compartment, including the inherited
guest or administrative grant namespace, independently of caller and effective target.
Explicit transfer authenticates profiles, domains, grants, closure captures and
all target and receiver edges. For each flagged closure it requires the arrow
point and checks its scope against the closure's verified captures. For each
arrow point it requires a corresponding flagged closure with that exact capture.
Explicit transfer can enumerate these records. A cold invocation checks only the
selected closure and its scope.
A tagged scope can retain earlier activation state without a surviving arrow.
Require a binding exactly for each tagged scope and authenticate its constructor.
Reject extra points on incompatible owners, inherited lexical-this points on
flagged arrows, stale and wrong-artifact references and invalid saved operands.

Save private superclass snapshots in their exact verified Value slots. Validate
Object or null and any object identities on restore, without imposing
constructibility, re-reading the constructor parent or recomputing the snapshot.
Likewise save and authenticate protected receiver and extended reference slots
under the verified Await/Yield position, including Raw and Canonical key rules.
Verify exact ingress and spread owner/shape for registered SuperCall resumptions.
A live private role has no independent guest Value or exposure path.
A selected restore uses bounded reads from the saved operand layout and closure
capture, with no new resumable constructor frame.
An explicit derived constructor itself is ordinary synchronous guest code.

## Native allocation and work

Use the [semantics registry](script-derived-classes.md) for guest-observable
algorithm order. Extend the constructor dispatch chosen by exact intrinsic or
native-backed authority. Canonical native aliases select the same implementation
and target equality. A public prototype never authenticates a role.
The fallback is constructor-specific in the authenticated target's Realm.
The fallback uses normal constructor/compartment identity, including bound
target resolution where required. Its read is internal and runs no guest getter.

| Dispatch | Allocation and tariff composition |
| --- | --- |
| Object | On a distinct target use the normal fresh ordinary allocation unit and selected prototype persistence. Bypass argument boxing and conversion. |
| Array | Resolve prototype before the single-number length branch, then inherit Array allocation and per-element work. Install the selected prototype as part of allocation. |
| Boolean and Number | Keep distinct-target support in the existing scalar path, including conversion before prototype lookup. Use the inherited boxed allocation and persistence debits. |
| String | Resolve prototype after String conversion and before branded allocation and indexed views. Keep the inherited UTF-16 and allocation debits. |
| Error family and AggregateError | Keep the existing parameterized path and its allocation before message, cause and iterable processing. Use its existing lookup, allocation, prototype and property/iterator debits once. |
| Map and Set | Keep ordinary same-target behavior. Use the selected prototype at branded distinct-target allocation, before any live adder Get when the input is non-nullish, then the admitted iterator and adder operations. Keep existing per-entry, Get, call, copy and mutation costs. |
| Promise | Check callable executor before prototype lookup. Install the selected prototype before invoking the executor. Keep inherited Promise, resolver, call and settlement costs. |
| ArrayBuffer | Perform length and options conversions before prototype lookup. Keep existing quota enforcement, allocation and byte costs for the supported fixed-length form. |
| Uint8Array | For the numeric overload perform ToIndex before prototype lookup. For Object overloads select the prototype before reading the iterator, offset/length or array-like properties. Charge the inherited view, backing storage, byte read and initializer work. Preserve buffer alias and view offsets. |
| Iterator | For distinct targets allocate an ordinary object with selected prototype or Iterator.prototype. Charge one allocation unit plus prototype persistence. For same-target construction keep the existing TypeError. |
| Compartment | Get the distinct target's prototype before even validating the endowment bag. Use its Object result or the target Realm's Object.prototype fallback. Keep accessor-free endowment validation, then allocate the branded compartment with that selected prototype and the inherited private receiver and global records. Invalid bags publish no child, global, or grant. |
| Manifest ThrowTypeError constructors | Preserve the existing rejection, including disabled dynamic compilation. No prototype lookup or allocation follows that rejection. |

Compartment follows the receiver allocation semantics of the repository's
[SES ordinary Compartment function](../upstream/ses-compartment-construction.md),
which stores authority on its constructed receiver.
Same-target native construction retains the shared Compartment.prototype and the
existing fast path. The native receiver brand is independent of the guest-visible
prototype. Calls of inherited compartment methods on unbranded objects still fail.

Where a path already performs the correct prototype lookup or persists a selected
prototype with the profile 33 cost, retain that exact debit once.
For newly parameterized native paths add one unit immediately before the one
ordinary prototype Get, plus inherited property traversal and callback work.
Add one unit before writing a nondefault prototype record when its inherited
allocation helper has no matching debit. Default paths have no new write charge.
Install the selected prototype before any allocation-dependent guest callback.
Do not implement a distinct-target branch by rewriting the eventual result.
For a newly needed distinct-target iterator or adder operation apply the
governing Iterator or Get/Call tariff with no family-specific multiplier.
For an admitted Array input to distinct-target Uint8Array, GetMethod for
Symbol.iterator after selecting the prototype.
A present method uses the governing Iterator opening, call and step work.
Before retaining each yielded Value, enforce the inherited 65,536-element and
1,048,576 cumulative UTF-16 code-unit bounds, and charge one initializer unit
plus normal string units for a String.
After collection, debit backing allocation and initialize from the retained
Values in order.
A nullish method selects the array-like path. Read the Array length once, debit
backing allocation and one initializer unit per selected index, then Get and
convert each index before proceeding to the next.
Both paths allocate branded storage and install the selected prototype before
numeric conversion. The same-target Array initializer retains its prior path.
Check the exact reachable constructor inventory against the manifest and
heap-backed constructor classifier independently of the implementation.
An unrecognized constructible identity is a release failure. It cannot silently
enter an ordinary fallback algorithm.

## Schedule and bounds

All opcodes cost one per dispatch, including instructions that only establish a
private role. Compose the following additions with the earlier work schedules.
Each point path pays before accessing storage, including absent and invalid reads.
Charge logical reads at the same rate after a cache hit. The tagged scope uses its
normal scope allocation and kind-read tariffs with no second metadata charge.
Do not add speculative point reads to earlier profiles or unrelated callables.

| Work | Additional debit |
| --- | --- |
| DerivedClassBegin | Inherited ClassBegin scope and optional named TDZ allocation work. |
| DerivedClassHeritage | One for heritage classification. For nonnull heritage one before IsConstructor and one before its ordinary prototype Get, plus inherited validation and traversal. Pay the rest of the inherited ClassBegin tariff once, including actual name length, class descriptor writes and captures. Pay one per necessary nondefault prototype write when the corresponding allocation helper has no matching debit. |
| Stage transitions and abandonment | Inherited ClassMethod, ClassKey, ClassEnd and formed abandonment work. No companion or lifecycle mutation for preformation cleanup. |
| Binding and arrow points | One before each read or mutation, plus one per encoded byte of a bounded present point before decoding or validation, or per canonical byte before writing. The eight-byte pointer uses the same rule. Charge one per capture identity comparison and inherit role, Code, object and home checks. |
| This and SuperReceiverBegin | Pay one semantic receiver load unit before checking initialization, plus applicable binding point work. A protected initialized receiver and subsequent consumers need no further lookup within that reference. |
| SuperCallBegin or default derived resolution | One before the active constructor prototype read. Use existing bounded prototype and identity validation. |
| SuperCall and default derived dispatch | One before IsConstructor on the captured superclass plus inherited role checks. Use one ordinary construct dispatch and charge original arguments/spread and bound work once. On successful explicit SuperCall pay one before BindThisValue validation, plus applicable current binding read and mutation work. |
| Explicit derived construction | Use inherited class authority and activation charges once, without the base receiver prototype Get or allocation tariff. Pay binding initialization at its actual write. Pay one receiver load for undefined completion plus point work. |
| Synthetic derived construction | Inherit class authority and one dispatch depth entry. Apply the default resolution and dispatch rows with no guest activation, binding or receiver allocation of its own. |
| Saved preformation slot | Use the inherited private class slot traversal, point read/put/delete and captured-scope comparison debits. Each new forward or reverse operation costs one unit. |
| Saved superclass, receiver and reference state | Use the inherited Value and frame save/read debit for each slot and one before verifying each additional selected private role. Retiring the corresponding stack slots is covered by inherited unwinding. |

Use the existing delivery depth of 64 function calls and one Script frame.
Each derived dispatch, including default dispatch, consumes one active level,
as does each inherited forwarding hop that normally consumes an active level.
Do not circumvent the limit through a native constructor or a synthetic default.
Reuse the existing 256 prototype walk bound and 65,536 combined argument bound,
including bound prepends and spread collection. Use the existing frame, scope,
point and artifact limits and check counts and sums before traversing or allocating.
The new point byte limit derives entirely from inherited Value limits.
No source-wide or heap-wide scan is necessary on regular entry or resume.
Each work charge and failure follows the governing delivery rollback behavior.

## Byte fixtures and acceptance

These local encodings are independent of Code section framing.
Test equivalent malformed mutations, including unreachable placements.
The byte offset in each opener is relative to its own function.

| Fixture | Bytes |
| --- | --- |
| Profile 34 header after magic | `02 00 22 00 01 00 00 00 00 00 00 00` |
| Derived default flags | `00 90` |
| Derived explicit flags without formal flags | `00 88` |
| Anonymous DerivedClassBegin with end 37, entry 1, and heritage commit at 36 | `76 25 00 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00 24 00 00 00` |
| Heritage commit and empty class completion | `77 74` |
| Empty SuperCall with opener at 13 and finish at 18 | `78 12 00 00 00 79 00 00 00 00` |
| Saved preformation scope 258 and opener at 13 | `00 00 00 00 00 00 01 02 00 00 00 0d` |
| Saved scope 258's owner, async frame 259 slot 0 | `00 00 00 00 00 00 00 01 03 00 00 00 00` |
| State 0 for constructor 257 and target 257 | `00 00 00 00 00 00 01 01 06 00 00 00 00 00 00 01 01 00` |
| Same binding in state 1 with receiver 260 | `00 00 00 00 00 00 01 01 06 00 00 00 00 00 00 01 01 01 06 00 00 00 00 00 00 01 04` |
| Arrow capture of parameter scope 258 | `00 00 00 00 00 00 01 02` |

The following full artifact fixtures use exact ASCII source with no ending newline.
Verify source and Code SHA-256 separately before comparing canonical bytes.

| Source | Source SHA-256 | Code SHA-256 |
| --- | --- | --- |
| `1;` | `b1150986838630578aeeda230bd579d0afb3bad2d281ddf9f01b8c4dd47d95a5` | `d62d0c91e26e3a1ffcae23acf7edfeb7de54a77139d1478d3c898b20cdf41008` |
| `(class extends null {});` | `981f7e30a4d282cc98721edeb6dc91cd47d626f562ea49ec93a7dca4f1623097` | `09ac6d36bbe17b6307079fa0192a42ca834f2f78aa8e941733ba07fabfea6d75` |

Full artifact for `(class extends null {});`

```text
50 49 47 49 52 4f 4e 00 02 00 22 00 01 00 00 00
00 00 00 00 8b 00 00 00 98 1f 7e 30 a4 d2 82 cc
98 72 1e de b6 dc 91 cd 47 d6 26 f5 62 ea 49 ec
93 a7 dc a4 f1 62 30 97 04 00 00 00 00 00 00 00
3c 00 00 00 02 00 00 00 00 00 00 00 28 00 00 00
00 00 00 00 00 00 01 00 00 00 00 00 00 00 00 00
00 00 00 00 28 00 00 00 0f 00 00 00 00 00 00 00
00 00 01 00 00 00 00 90 00 00 00 00 00 00 00 00
04 00 00 00 00 00 00 00 37 00 00 00 3e 00 00 00
00 00 00 00 00 00 00 00 00 76 25 00 00 00 01 00
00 00 00 00 00 00 00 00 00 00 00 24 00 00 00 11
77 74 2e 2f 3e 00 00 00 00 00 00 00 00 00 00 00
00 10 31
```

Use the profile 33 envelope control body unchanged for `1;`.

Read these point vectors under authenticated state and verify exact re-encoding.
Use compile and decode fixtures for explicit/default derived roles, await in heritage,
await in a computed key, forwarded captures, bind during formals, and both
argument layouts. Mutate independent fields, private operand roles and creation
sites, including in dead code. Preserve earlier bytes, work, grants and source
digests, and test reader and transfer rejection in both directions.

Run native Memory controls and fresh-process SQLite flows with actual Code grants.
Park and publish while a generator or async frame is in heritage, in a computed
key, and in an async arrow after SuperCallBegin while awaiting an argument containing
a spread. Change the active constructor's parent before resolving the arrow's
argument and check that it dispatches the original snapshot. Change an enclosing
class's name cell or stage records in a corrupted copy and reject restore.
Run a rejected-resume control and ensure earlier guest effects and normal unwind
commit, while failed storage, bad authenticated state and one-short fuel roll back.

Compare paired profile 33 and 34 internal alternate-target native probes of
Compartment with a target getter logging access before a valid or invalid bag.
Profile 33 retains the historical no-Get shared-prototype path. Profile 34 gets
once before bag validation and honors an Object prototype. Also use a returning
primitive getter to witness Object.prototype fallback, a throwing getter to
witness precedence, and a guest derived class to witness retained native
receiver authority after fresh SQLite reopen. Check a same-target control on both
profiles and a borrowed compartment method on an unbranded object.

Save multiple arrows before initialization, give each closure independently
reachable state, and reopen between creation, first successful bind and subsequent
reader/invoker deliveries. Include an async arrow that only needs the binding,
one that only needs `new.target`, one requiring both, and a derived property's
early receiver failure before a side-effecting computed key.
Check unrelated closures incur no reads, stale binding aliases fail, and captured
target and already initialized receiver identity survive replacement returns.
A duplicate bind after a superclass effect and a throwing superclass must have
distinct guest observations.
Use exact and one-short budgets from the debit trace and inject failures on each
binding transition and stage point mutation. Compare head, frontier, outputs,
queued jobs, and committed records against uninterrupted controls.
Exercise retained consumer reply with the same selected Code, grant and durable
binding, then browser parity and SQLite/IndexedDB transfer once available.

Use independent implementer and check-writer inputs from the pinned graph,
recording exact commands, inputs and per-case disposition.
A generated leaf can be locked only under the applicable
[Rust graph verification procedure](../holes/rust-checks.md).
Compile, execute and trace the broader integration independently of the leaf lock.
