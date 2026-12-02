---
id: script-base-class-abi
kind: registry
target: rust
depends: [base-classes, base-class-profile, script-classes, script-wire-evolution, script-object-methods, script-binding-patterns, script-generators, script-uint8array-iteration, heap-point-records, checkpoint-store, consumer-message-delivery, fuel]
affects: [LANG-PROFILE-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1, BROWSER-PARITY-1]
---

# Public base class ABI

## Compatibility

| Profile | Wire | Goal | Mask | Checkpoint | Script schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| 32 | 1 | 1 | `0xffffffff` | `32` | `pigiron-script-work-32` | `locked-realm-bootstrap-v15` |
| 32 consumer | 1 | 1 | `0xffffffff` | `32+consumer-invoke-1` | `pigiron-script-work-32` | `locked-realm-bootstrap-v15` |

The consumer delivery schedule is `pigiron-script-work-32+consumer-invoke-1`.
It inherits the preceding consumer delivery tariff and codec.
Use exact tuple selection and the existing Code, source digest and grant identities.
The twelve header bytes following the magic are `01 00 20 00 01 00 00 00 ff ff ff ff`.
Every published earlier tuple keeps its original gate, manifest, wire bytes and work schedule.
Compilers can target both profiles 31 and 32 in one binary by selecting their registered
rows. The runtime opens each lineage as its governing row, including consumer deliveries.

## Function and instruction encoding

Keep the four existing body sections, their framing, the function record layout and the
canonical constant pool.
Assign these mutually exclusive bits in the existing u16 function flag word.

| Bit | Role | Existing flag combinations |
| --- | --- | --- |
| 11, `0x0800` | Explicit base constructor | Formal-layout bits as applicable. Unnamed wire entry, zero self, method, arrow, inherited home, generator and async flags. |
| 12, `0x1000` | Default base constructor | No other flags, parameters, name, protected regions or destinations. Depth 1. Exact code `3e`, twelve zero bytes, `10 31` (empty InstantiateBody, Undefined, ReturnFunction). |
| 13, `0x2000` | Class member | An existing ordinary, getter or setter method flag word, including supported generator and async method forms. Unnamed wire entry. |

Bits 14–15 remain reserved. Bits 11–13 were reserved in profiles 1–31.
The Script entry has no role. Explicit constructor bodies verify with a method home,
including their parameter expressions and inherited-home arrows.
Default bodies provide exact entry identity and are never dispatched.
Existing creation instructions reject all three roles, including instructions in dead code.
Each class-role entry has exactly one referencing creation instruction anywhere in the
artifact. A class begin can reference either constructor role. A class method creation
references exactly a class member. Nested bodies are independent function entries.

All operand integers are u32 little-endian unless specified.
Offsets are byte offsets relative to the owning function's code start.
A nullable String reference is zero or the canonical u32 String pool index plus one.
Class entry indexes use the existing nonzero function index, where Script is index zero.

| Byte | Instruction and operands | Effect |
| --- | --- | --- |
| `71` | ClassBegin: end offset, constructor entry, binding String reference, u8 name mode, inferred String reference | Open a fresh class scope and builder. Mode 2 reads the enclosing object literal's pending property key in place. |
| `72` | ClassKey | Replace a raw computed-name operand with its canonical property key through the inherited ToPropertyKey path. |
| `73` | ClassMethod: member entry, u8 flags, literal String reference | Define next member. Flags bit 0 means static, bit 1 means computed. Consume the ClassKey result only for computed members. |
| `74` | ClassEnd | Close the matching builder and lexical scope and produce one ordinary constructor Value. |

ClassBegin name mode 0 uses the binding String or the empty String and requires inferred
reference zero. Mode 1 requires binding zero and a nonzero inferred String reference.
Mode 2 requires both references zero. All other modes are invalid.
A binding reference must name a legal strict binding identifier.
Mode 1 implements identifier and literal property NamedEvaluation.
Mode 2 requires the exact object literal target and its pending key at the top of the
operand stack (`T,K` in the object-method ABI).
ClassBegin reads K in place, preserving its owner, preparation site and stack position.
The builder's operand floor sits above K, including while a computed member key suspends.
ClassEnd leaves `T,K,constructor` for the immediately following ObjectLiteralDefineComputed.
Require this matching instruction and its sole ingress even in unreachable code.
No ordinary stack instruction gains access to K.
Apply NamedEvaluation at eligible variable, binding and formal defaults, identifier
assignment (including supported logical forms), and object property value initializers.
Parentheses around a directly anonymous class preserve the right-hand expression's
eligibility. A parenthesized assignment target does not supply an identifier name.
Check both `a = (class {})` and `(a) = class {}`, including the corresponding
short-circuit assignment forms. The literal ProtoSetter evaluates its value in mode 0. For
`({__proto__: class {}})`, the new prototype has the empty name. A computed property
`({['__proto__']: class {}})` uses mode 2 and its own class has name `__proto__`.
Test `let k = Symbol('key'); let o = {[k]: class {}}; o[k].name` for `[key]`
and the same object property identity after a cold reopen.
Reject mode 2 for an ordinary operand, a mismatched literal key, or an earlier profile.
Named classes ignore contextual inference. Plain member assignment does
not infer a name. A computed Symbol supplies the same naming transformation as a Symbol
method key, without a getter/setter prefix. An inferred name creates no inner binding.
[SetFunctionName](../upstream/ecma262-class-name.md).

The ClassMethod flag byte may use only bits 0 and 1.
Computed members require literal reference zero and immediately follow ClassKey.
Each ClassKey immediately precedes exactly one computed ClassMethod in the same builder.
Uncomputed members require a nonzero literal String reference, including an empty or
numeric name after the ordinary compile-time property-name conversion.
Reject uncomputed static `prototype` and uncomputed instance `constructor` in ClassMethod.
The source parser applies class grammar and constructor early errors independently of
low-level verification. The explicit constructor is parsed as a distinct class method
role, even if its source position follows other elements. During lowering, reserve
the constructor function index before lowering any element of that class. Empty
class elements emit nothing. Program evaluation of computing a method key retains the enclosing receiver,
super access and expression context, with the class binding now in lexical scope.

### Control-flow proof

Build a structural interval map in one pass per function: ClassBegin pairs with its
forward ClassEnd, intervals nest, and every ClassKey, ClassMethod and ClassEnd belongs
to the innermost interval. Each interval records its ordered member instruction
offsets and exactly one constructor entry. Assign zero-based member ordinals in
linear byte order excluding nested intervals. Limit simultaneous builders to 256
and count classes in the inherited 256 combined frame slots for protected completions,
iterators, patterns, spreads and object literals. Apply the existing operand, scope,
entry, op and artifact limits. All arithmetic and indexes are checked before allocation.

Use exact verifier merge state for builder nest and progress, stack floor, and lexical
scope. A builder records its opener, end, next member ordinal, operand height at entry,
and the ClassBegin lexical opener. ClassMethod advances
the ordinal at its structurally assigned member only after a successful definition.
Require no extra operand above the floor at an uncomputed method, exactly its canonical
key at a computed method, and no extra operand at ClassEnd. The scope stack at member
attachment or completion has the class opener at its local top. ClassEnd requires full
progress and pops that scope. No instruction can pop the class scope, alter private
state or consume operands below the active class floor inside the interval.
The verifier checks every instruction structurally, including unreachable instructions,
and rejects explicit branches crossing live intervals or skipping/repeating member
attachment within an interval, including unreachable branches.
A branch may reach the beginning of a whole class or skip one from outside.
ClassMethod and ClassEnd require sequential entry.
Use the protected-flow verifier's normal and abrupt paths to prove truncation to an
enclosing known lexical scope and the appropriate retained builder stack. A completion
generated in a key can leave the class through inherited abrupt routes. A host-injected
generator return/throw and a rejected Await use the same unwinding rules.
Expose builder layout, including exact progress and local scope position, for every
verified Await, Yield, and yield-delegation site at which a builder can be live.

## VM evaluation and entry

The outer class declaration binding is an ordinary mutable lexical TDZ cell, including
at Script top level. Declaration instantiation creates it with the other lexical names.
Bind it using the inherited lexical initialization after ClassEnd and produce Empty
statement completion. A thrown ClassBegin or member leaves the outer cell uninitialized.
Neither class declarations nor their inner bindings create a global property.

At ClassBegin materialize a fresh ordinary lexical scope even for anonymous definitions.
For a named class add an immutable, uninitialized cell with the verified name.
Create the instance prototype with Object.prototype as its immediate parent.
Create a constructible guest Function with Function.prototype as its immediate parent
and install its name and length by the inherited function descriptor mechanisms.
The constructor own `prototype` property is fixed and nonenumerable.
Install a writable, nonenumerable, configurable `constructor` backlink on the instance
prototype. Persist the closure, class companion and explicit-constructor home before
the first element. The default constructor has no `method-home` point.
Ordinary function creation's provisional prototype allocation and self-binding setup
are omitted for both constructor roles. Ordinary closure records capture the class scope
as their final scope. Keep the inherited arity rule, and use zero for the default body.

Reuse the existing method constructor, generator and async prototype logic, Function
name conversion and descriptor helpers for the public class member role.
The exact home is the active class's constructor for static members and the instance
prototype for instance members. The closure captures the same scopes as the constructor.
Stage its member companion with the closure before the descriptor attempt so an
abandoned member still has valid role metadata.
Use the inherited data or accessor definition with enumerable false, writable for
data descriptors and configurable true. Preserve an opposing own accessor.
Computed static `prototype` reaches the existing own-property definition check with
its canonical key, after method Function creation and naming as in MethodDefinitionEvaluation.
The fixed incompatible `prototype` descriptor causes a TypeError.
Method calls and lexical arrows use the current prototype of the recorded home
and the actual strict receiver. An ordinary nested function cannot inherit that home.
At ClassEnd restore the outer lexical scope, initialize the immutable inner cell
with the constructor, mark construction complete and emit the constructor.
On guest abrupt completion mark each abandoned building constructor in innermost-first
order and leave its inner cell uninitialized. A closure that escaped during key
evaluation can still observe that uninitialized cell. Preserve preceding key effects.

Use the inherited fixed constructible Function kind for IsConstructor, including
bound construction. Dispatch verifies the closure, its exact Code role and class
companion before any ordinary invocation or construct body work.
Ordinary Call of either verified constructor role throws TypeError in the associated
Realm before defaults, arguments-object or body work.
The only body bypass of that Call rejection is a private Rust construct dispatch
after a verified explicit constructor role, effective new target and receiver allocation.
Do not expose a VM instruction for this bypass.
Get `newTarget.prototype` once with ordinary property semantics. Use its object
value including native objects, otherwise use Object.prototype of the effective
new target's Realm (the shared locked Realm). Allocate the receiver only after
successful Get. Constructor body executes in its captured compartment with its
actual receiver and method home. Return an object or native object result in preference
to the receiver, or the receiver for primitive/implicit results. Propagate throws.
The default construct path returns the receiver without creating a parameter scope,
arguments object, or body frame and without guest argument iteration.
Keep bound-call and bound-construct forwarding, including effective new target
substitution. Inherited ordinary function and member call paths retain their roles.
Preserve the existing Function.prototype.toString source-availability policy.
[Class [[Call]]](../upstream/ecma262-class-call.md),
[base [[Construct]]](../upstream/ecma262-class-construct.md),
[default prototype](../upstream/ecma262-class-prototype.md),
[bound forwarding](../upstream/ecma262-class-bound-forwarding.md),
[home parent lookup](../upstream/ecma262-class-super-base.md),
[super receiver](../upstream/ecma262-class-super-reference.md).

## Checkpoint points

Use Execution for every new point. Concatenate the literal ASCII prefix in the table
with the supplied key fields. All encoded numbers, byte offsets and object identities
in these points are big-endian, as in the inherited suspension codecs. Object and frame
identities are nonzero. Function zero denotes Script only in a defining-site field.

| Prefix | Key suffix | Value in field order |
| --- | --- | --- |
| `script-class-constructor/` | constructor ObjectId | defining function u32, ClassBegin offset u32, instance prototype ObjectId, class scope ObjectId, lifecycle u8. Exactly 25 bytes. |
| `script-class-member/` | member ObjectId | constructor ObjectId, ClassMethod offset u32. Exactly 12 bytes. |
| `script-class-builder/` | suspension kind u8, suspension ID u64, slot u32 | constructor ObjectId, ClassBegin offset u32, next member ordinal u32. Exactly 16 bytes. |
| `script-class-builder-owner/` | constructor ObjectId | suspension kind u8, suspension ID u64, slot u32. Exactly 13 bytes. |

The constructor lifecycle is 1 building, 2 complete, 3 abandoned.
The suspension kind is 0 async, 1 generator.
The slot index is zero-based and ordered outermost first.
There is no guest Value encoding for a builder.
The constructor closure supplies its owning Code digest, home compartment, global,
exact entry and captures. The class scope in the companion is its last capture.
The companion's immutable link to the instance prototype is backed by the fixed own
constructor `prototype` descriptor. The prototype and scope have Ordinary kind and
distinct identities. The mutable backlink on the prototype and the constructor's
ordinary `name`, `length` and [[Prototype]] are guest properties and are never used
as authority. In particular, methods may outlive replacement or deletion of their
public descriptors or changes to their home prototype.

At profile 32 only, append a u32 class-builder count to the inherited async continuation
and generator frame headers. The addition applies to these headers even if the count is
zero. Append to the shortest canonical inherited async header for the frame's other
dimensions. Decode under the governing profile before interpreting its variable-length
prefix. Each persisted generator frame, including one at GeneratorStart, uses 104
bytes in this profile. Generator status tags, the completed state without a frame, and
ordinary closure codecs stay as inherited.
Add the count to the combined frame dimension bound before traversing any
slots. Validate it against the active builder layout at the saved suspension. Stage the
forward and reverse points with frame capture. On frame consumption, replacement or
close, remove both sets of old points in the same group. A replacement may retain a
constructor at a new verified progress; each building constructor in committed storage
has precisely one owner, and exhausted/abandoned frames leave no owner.
Use the same transition for async resuspension and repeated or delegated yields.

### Selected reads and transfer

On entry to a class constructor or member, require its verified class role and companion.
Validate the constructor against its closure and the exact defining Code instruction
and entry, with valid compartment/global and captured scope identities. Require a
complete lifecycle and, for a named class, its immutable initialized cell with the
constructor identity. Check the fixed prototype descriptor and explicit constructor
home against the companion, or absence of a home for the default path.
For a member, resolve the constructor in the same Code, derive its unique member role
and static flag from the exact ClassMethod and enclosing ClassBegin, and check the
actual recorded home and captured scopes against the constructor. This is a bounded
association check even if the guest removed the method from the home.
Use existing arrows' home and scope capture rules without a new arrow record.
A class member callee in a continuation or generator uses these same checks before
its retained frame executes.

For each live builder in a restoring frame, require a building companion,
constructor/prototype/closure/realm agreement and the same Code as the frame.
Compare the function, opener, progress and slot against the exact verified layout.
Match the actual materialized scopes through the class scope to the constructor
captures, in order. Check the named cell is immutable and uninitialized.
Check the exact owner point against this frame and slot before exposing the restored
state to instructions. No scan of methods, descriptors or Code grants is required.
Validate inherited operands, scopes, code and activation metadata as usual.
A key suspension resumes in the same class and retains prior attachments without
rerunning allocation or evaluation. The drop path preserves already published effects.

Class constructor, member, scope, prototype and owner relations are durable references
under the exact governing profile. Class roots from frame sides and companions survive
reopen and transfer. An abandoned constructor and its earlier member records can be
left in the heap after a guest throw. Their graph is well formed and transferable,
including the immutable uninitialized name cell. Their role cannot dispatch guest code.
A complete or abandoned constructor cannot own a saved builder. An ordinary heap
value cannot be manufactured from a builder slot. The verifier prevents guest escape
of the incomplete prototype, constructor and attached members before ClassEnd, while
normal values and closures made by key expressions can escape.

Administrative open stays lazy. Cold entry resolves selected Code and points through
the existing exact digest and cache model and never searches for compatible profiles
or re-creates a grant from a closure. Source admissions and administrative and guest
grants keep their existing digest and home checks. A constructor or member may be used
through a reference transferred to an authorized compartment even when it lacks the
source grant. Invocation uses the recorded home and grants no authority to evaluate
the source in that compartment.
Reject missing required or indeterminate class state as execution corruption, retaining
the inherited missing Code and incompatible-lineage dispositions.
The explicit transfer reader validates class side records bidirectionally against
roles, owning function and site maps, immutable cells, frame layouts, lineages and
allocation frontiers before destination publication. Reject orphans, duplicate owners,
cross-profile and wrong-space points, extra slots and companion data on ordinary
closures. Only the transfer reader enumerates these namespaces.
All logical reads use bounded point lengths and the inherited artifact size, hash and
verification limits. No class method or property enumeration occurs during guest
cold entry or suspension restore.

## Work and atomicity

In profile 32 keep the inherited per-op debit and all prior operations' work.
Use checked unsigned accounting through the normal `charge` path.
Each row below is additive to the per-op debit. Inherited helper work is charged once.
A class-specific point, including each mandatory validation read even if cached, costs
one unit per logical read or mutation. A failed point lookup still incurs its unit.
Apply the point charges before reads, puts and deletes. A cold or cached Code lookup
uses the existing logical rule. Validation reads of existing points used solely to
establish the class role cost one unit each before reading, except where an inherited
helper already charges for that exact read.
Debit one unit per compared capture identity for class scope and member association
checks. Repeated class-side validation within one invocation shares the already
validated record. Code and key conversion callbacks continue to use the ordinary call budget.
All rows below list increments beyond work performed by inherited helpers.

| Work | Class-specific debit before work |
| --- | --- |
| Begin | One for each scope/prototype/function allocation, one for capture per materialized scope, one for the named TDZ cell when present, one for name conversion per UTF-16 unit of the produced name using inherited Symbol naming rules, one for each length/name/prototype/backlink descriptor definition, one per closure/home/constructor companion write. |
| Key | Existing charged ToPropertyKey including callbacks and string copies. No class-specific surcharge. |
| Method | Inherit callable formation, name, home and capture costs. Charge the inherited computed-key unit rate for a computed String key, one for the member companion write, one for an accessor counterpart read, one for the attempted own descriptor define. |
| Finish | One for named cell initialization when present, one for completion companion write. |
| Abandon one builder | One for abandonment companion write. Existing frame unwinding covers the corresponding scope and operand truncation. |
| Class Call rejection | One ordinary call entry debit, class authority validation, and inherited guest TypeError materialization. No argument-binding or activation debit. |
| Class Construct | Class authority validation, one for the single prototype Get plus its inherited lookups, one for receiver allocation plus inherited prototype persistence. Explicit roles then pay the existing activation and body charges once. |
| Suspension save/load or release | Use the inherited header read/write tariff. One unit for private slot traversal before each slot, plus one per forward/owner point operation, class validation reads on restore, and one per capture-scope association compared to the existing frame and constructor lists. |

The Begin debit for materialized scopes, naming, allocations and descriptor work is
charged directly only where the inherited helper does not already charge that action.
Defining a class with zero members still pays for formation and role authentication.
A method's failed own definition consumes all work attempted through that definition
but no later member or completion debit. Allocation and point staging after a debit are
checked in the ordinary delivery group. Check count sums, scope indices and work sums
before any copy/allocation that they govern. Store errors, resource failures and fuel
exhaustion abort the entire turn, including allocations, companion transitions, scopes,
grants, outputs and generator/async ownership transitions. A guest catchable throw uses
the ordinary completion channel and commits preceding guest effects if the turn commits.

## Byte fixtures

Exact source is ASCII with no ending newline.
The class fixtures are normative ABI encodings. Verify canonical decode and re-encode,
and compare native compiler bytes before qualification. The native 31 compiler is
the predecessor control for the inherited source.

| Exact source | Profile | Source SHA-256 | Code SHA-256 |
| --- | --- | --- | --- |
| `1;` | 31 | `e9cdfcbb69b4cc2ace5a1bd7fe24e43818d0f7a9e9ec2c88a82e6ece6414f34b` | `c0a1b0a5da9a626c0721f04d4affc6fb64fd832d2173d142b39c511ef1307c36` |
| `1;` | 32 | `1874606893490852b7aa214dee961d92673a4aa1e716ee75ac26c74f02d86db6` | `d391d6048d0f1e34ad3f1bd254324ee8e90b0dcdfdcbf3d607990488d2dfcd13` |
| `(class {});` | 32 | `8604f55ef17924dc979b35b00d3c8e174dc47fc110fac81799a07a4ead8ab61d` | `f74397978dd9bd51d80607921c17da18645249a13d1f31ea78acc93371c5876f` |
| `(class { ['m']() {} });` | 32 | `1b868660a5d8f696d1c6a56d7c49b523ead722b72fd92790ef35afcfbe80c124` | `4c3e8b0f14f70eb83a5854c54f521487d16dbb8afed1a9cd5621f8a750943b2d` |
| `(class { constructor() {} });` | 32 | `d69a60d95621514be4613b13895ae37bb8183c3a88bc6d19d7c73d4305011af2` | `8d222904c25d2d558e39b3d2c0a15355f9cfd99b9e114d42eb16d3fac84630fa` |

Full artifact for `(class {});`:

```text
50 49 47 49 52 4f 4e 00 01 00 20 00 01 00 00 00
ff ff ff ff 85 00 00 00 86 04 f5 5e f1 79 24 dc
97 9b 35 b0 0d 3c 8e 17 4d c4 7f c1 10 fa c8 17
99 a0 7a 4e ad 8a b6 1d 04 00 00 00 00 00 00 00
3c 00 00 00 02 00 00 00 00 00 00 00 22 00 00 00
00 00 00 00 00 00 01 00 00 00 00 00 00 00 00 00
00 00 00 00 22 00 00 00 0f 00 00 00 00 00 00 00
00 00 01 00 00 00 00 10 00 00 00 00 00 00 00 00
04 00 00 00 00 00 00 00 31 00 00 00 3e 00 00 00
00 00 00 00 00 00 00 00 00 71 1f 00 00 00 01 00
00 00 00 00 00 00 00 00 00 00 00 74 2e 2f 3e 00
00 00 00 00 00 00 00 00 00 00 00 10 31
```

For the explicit empty constructor fixture, the Script body is identical and entry 1
is the ordinary empty function body `3e`, twelve zero bytes, `10 31`, with flags
`00 08`. For the computed fixture, the String pool has only `m`. Entry 1 is default,
and entry 2 is an empty function body as above with flags `40 20`.
Its Script body starts with `3e` plus twelve zero bytes, then:

```text
71 2f 00 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00
01 00 00 00 00 72 73 02 00 00 00 02 00 00 00 00 74 2e 2f
```

A constructor companion for defining function 0, Begin offset 13, prototype 258,
scope 259 and complete lifecycle has bytes:

```text
00 00 00 00 00 00 00 0d 00 00 00 00 00 00 01 02
00 00 00 00 00 00 01 03 02
```

Change the last byte to 1 for a suspended builder or 3 for abandonment.
A forward builder point for constructor 260, Begin offset 13 and next ordinal 1 is
`00 00 00 00 00 00 01 04 00 00 00 0d 00 00 00 01`.
Its owner for generator id 261, slot 0, is
`01 00 00 00 00 00 00 01 05 00 00 00 00`.
These point vectors cover codec spelling independently of Code role validation.

Reject single- and multi-field mutations of these vectors and well-formed controls.
Cover wrong version or mask, unknown opcodes in earlier profiles, malformed or
combined flags, legacy creation opcodes, a class-role entry with no site, duplicate
creation sites, wrong entry kind, default body variation, bad static/computed mode or
key sentinel, mismatched or nonboundary ClassEnd, nonconsecutive key and attachment,
and jumps entering, escaping or skipping a member in a live builder.
Include each applicable mutation in unreachable code.
Assert exact widths, reserved fields and combined count bound for both frame headers.

## Native acceptance and parity

The [native SQLite work measurements](base-classes-native-cost.md) cover cold dispatch
with different amounts of live class state and exact-budget retries.

Run wire and program checks natively first.
Run the official inventory and profile comparison from the
[qualification registry](base-classes-test262.md).
Use actual SQLite files and independent fresh runtime-only processes for these vectors.
Cold resume uses saved Code, points and grants. Keep an uninterrupted control and
compare values, point graph, head, frontier, deterministic work and output at equal turns.

1. Provision independent 31 and 32 plain and consumer tuples.
   Publish a class in one compartment, send the class and detached methods to
   a second authorized compartment, and leave a third without a source grant.
   Close and reopen before the first dispatch. Verify direct and bound construction
   and method homes. Calling default, explicit or bound classes throws TypeError
   before default parameter effects. Check zero default length, explicit arity,
   primitive and object returns, strict receiver and receiver allocation.
   Reject source access without grants even after prior authorized cache warmup.
2. Publish a pending resolver and invoke a retained async closure containing
   `class C { [(trace += 'a')]() {} [await gate]() {} [(trace += 'z')]() {} }`.
   Close the process with trace `a` and ordinal 1 in its builder slot.
   Reopen, resolve the gate to `'b'`, and observe trace `az` and all three own
   methods in addition to the constructor backlink. Compare constructor, scope and
   prototype identities with the saved builder. Exercise rejection and a resolution
   value whose key conversion throws, with `() => C` escaped before the pause.
   On success it resolves to the same constructor. On failure the escaped closure
   throws ReferenceError, no later key runs, and preceding effects survive.
   Reopen and transfer the abandoned graph, including earlier method allocations.
3. Run a generator with an outer class whose computed expression enters an inner
   class over a Yield. Record both builders and reopen before resuming it.
   Verify both classes' homes, identities and source-order progress.
   Repeat with second and delegated yields, injected return and throw, and catch or
   finally above the class. Verify abandonment, owner removal, and preserved TDZ
   and preceding effects. Run one variant with an outer private object literal,
   spread, or protected iterator region.
4. Retain an accessor pair, detached static and instance methods, a class async
   method, a class generator method and a class inherited-home arrow.
   Change the call receiver and the actual home's prototype through an authorized
   compartment. Replace or delete the property that exposed the method.
   Verify the member still uses that exact live home and strict receiver after reopen.
   Check descriptors, both prototype chains, all name-inference modes, and inner
   binding identity after reassigning the separate class declaration binding.
5. Mutate native snapshot copies at every authority boundary. Include a replaced
   fixed prototype descriptor, wrong method home, swapped same-site constructors in
   concurrent frames, wrong name cell or realm, incompatible Code, wrong entry/offset,
   forged grant, extra or out-of-range slot, missing owner, and class-only state
   alongside an ordinary closure. Fail selected corrupt class dispatch and restore
   before guest effects. Fail enumerating transfers with any extra role state before
   publication. Ordinary closure dispatch needs no speculative class point lookup. Older readers reject profile 32.
   Compare 31 artifacts and actual charges across its original and newer readers.
   Exercise cross-profile installs and transfer in both directions for both tuples.
6. For definition, failed key conversion, failed computed static prototype property,
   Call rejection, default and explicit Construct, capture and cold resume, sum the
   tariff trace and require successful delivery with exactly that total. With one
   less unit and with injected store failures at descriptor, lifecycle and owner
   boundaries, verify prior head, frontier, records, grants, outputs and jobs.
   Retry from the original state. Where the selected program intentionally reports
   a guest throw, match its ordinary committed throw disposition at exact fuel.
7. After native acceptance, verify the same bytes and corruptions in Wasm.
   Cold reopen IndexedDB and transfer SQLite checkpoints in both directions with
   complete, abandoned and suspended classes. Verify companions and ownership,
   original admission and Code digests, unauthorized grants and unknown/mismatched
   tuple rejection. Compare work and observable results with native reference turns.
