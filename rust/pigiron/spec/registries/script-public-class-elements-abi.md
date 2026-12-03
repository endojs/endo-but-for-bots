---
id: script-public-class-elements-abi
kind: registry
target: rust
depends: [public-class-elements, script-public-class-elements, script-derived-class-abi, script-arguments-object, script-wire-evolution, script-object-methods, heap-point-records, store, fuel]
affects: [PUBLICCLASS-VERIFY-1, PUBLICCLASS-RECOVER-1, PUBLICCLASS-METER-1, PUBLICCLASS-COMPAT-1, PUBLICCLASS-QUAL-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Public class element ABI

## Compatibility

| Profile | Wire | Goal | Reserved | Checkpoint | Delivery schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- | --- |
| 37, PublicClassElements37 | 2 | 1 | 0 | `37` | `pigiron-script-work-37` | `locked-realm-bootstrap-v16` |
| 37 with retained consumer delivery | 2 | 1 | 0 | `37+consumer-invoke-1` | `pigiron-script-work-37+consumer-invoke-1` | `locked-realm-bootstrap-v16` |

Use exact tuple selection at provisioning, verification, reopen, and explicit transfer.
Keep the source and Code identities, four body sections, and retained consumer admission
and delivery formats.
Each earlier row preserves its own artifact bytes, checkpoint meaning, grant resolution,
schedules and Realm manifest.
Earlier readers reject the new tuple before decoding its artifact body or heap points.
New instructions, entry roles, name mode and points are gated to the new row.

## Private entries and instructions

Assign the existing little-endian u16 reserved word between max operand depth and
function flags in the function row. It is zero for the root and all inherited entries.
Under this row the sole additional values are 1 for a field initializer and 2 for a
static block body.
Both roles have zero flags, absent function name, zero declared arity and no formals.
Both use inherited verified operands, captures, regions and ordinary synchronous code
flow with the class element's lexical home available.
A field entry begins at offset zero with exactly one empty
`InstantiateBody([], [], [])` instruction.
In that role the instruction is only a verified body marker.
At execution it pushes the inherited empty lexical-scope slot, which is subject to
the ordinary scope bound, and performs no parameter, variable, arguments, allocation
or cell work. It pays the ordinary instruction debit.
The field entry returns its expression Value through ReturnFunction.
A static block body begins at offset zero with its unique InstantiateBody instruction
and uses the inherited strict body instantiation with zero actual arguments,
including its ordinary arguments allocation and its own var and lexical scopes.
It discards its statement result and terminates with Undefined and ReturnFunction.
Require a single ReturnFunction at the end of each synthetic entry.
In the block role require the terminal Undefined to be the sole normal predecessor
of that return.
Apply inherited live scope and capture bounds and call depth.
These roles are internal execution entries. No guest Function, constructor, method,
Closure record, generator or async activation can represent either private entry.
A nested function created in such a frame uses its own normal metadata and entry rules.

| Byte | Instruction and immediates | Normal result |
| --- | --- | --- |
| `7b` | ClassField: initializer entry u32, flags u8, key reference u32 | Commit one field to the owning builder's discovery progress. Zero initializer denotes absent. |
| `7c` | ClassStaticBlock: body entry u32 | Commit one static block to discovery progress. The entry must be nonzero. |
| `7d` | ClassFieldMakeNamed: function entry u32 | In a field initializer, create and push an ordinary, generator, async, or arrow function using the current field key as its name. |

Use little-endian instruction integers and existing function entry numbering.
ClassField uses the ClassMethod key encoding: bit 0 selects static, bit 1 selects
computed, and all other bits are zero.
The key reference is one plus the String constant index for a literal key and zero for
a computed key.
Immediately precede a computed ClassField with its ClassKey instruction and consume
exactly the one protected canonical key above the builder floor.
Only a computed ClassMethod or ClassField may consume a ClassKey.
The literal key restrictions in the semantics registry apply to all decoded ClassField
instructions.
An opener with a field name inferred from the active field key uses ClassBegin or
DerivedClassBegin name mode 3, with binding and inferred references zero.
Snapshot the field name through the existing string or Symbol function name operation
at the applicable constructor formation point, before nested static code runs.
Mode 3 does not borrow any operand from an enclosing literal builder.
Other opener name modes, including mode 2's literal consumer, retain their meaning.

A ClassFieldMakeNamed target must be a valid anonymous entry authorized by MakeFunction
under inherited flag, self, arrow and capture rules.
Treat it as a creation edge in all lexical owner proofs.
The current field key is a private activation value, available only to these naming
operations within the initializer entry itself.
The compiler emits the appropriate naming operation for direct NamedEvaluation of
the field initializer, including parenthesized forms per the pinned grammar.
Code verification restricts mode 3 and ClassFieldMakeNamed to field entries and admits
at most one such naming site per field entry.
No naming site in a descendant entry reads that private activation value.

## Verified discovery and initialization plans

Before reachability analysis associate each field and block with its innermost
formed class interval. Validate the whole decoded program, including dead code.
Each nonzero ClassField initializer operand selects a role-1 entry.
Each ClassStaticBlock body operand selects a role-2 entry.
These selections are injective across all code, including unreachable sites, and
every private entry is selected once by its corresponding instruction.
Reject any other creation or entry path, including MakeFunction, hoisted declarations,
named property creation, method attachment, constructor formation and incoming
saved-frame or callable references.
The verifier derives one lexical home per private entry from its owning site.
Admit SuperReference in that context and in proven inheriting arrows.
Disallow direct SuperCall and direct Await or Yield in a synthetic entry.
Treat it as a new non-arrow lexical receiver and new-target root in arrow proof,
independent of the enclosing class evaluation, even for a class defined in a derived
constructor or arrow.
An arrow using or forwarding a synthetic home's reference must have one creation
site and one unambiguous root under the inherited home proof.
Verify ClassFieldMakeNamed edges under the inherited lexical home, new-target and
derived binding graph rules.

The existing class slot remains sufficient.
Its stored ordinal (historically next member) counts committed methods, fields and
blocks in discovery order, skipping the explicit constructor and empty elements.
Keep the existing preformation slot for derived heritage.
Require sequential commit ingress, exact protected floor, scope, role and ordinal
identity at reachable joins, and the inherited prohibition on skipping or repeating
class work, even with unreachable code.
A committed field or block increments the ordinal without leaving an operand.
ClassStaticBlock has no key or initializer result during discovery.
Use the inherited builder end as the sole normal exit.
Keep the existing 1,024 operand and 256 combined private and protected region limits.
The derived profile's formation, receiver and SuperCall invariants remain independent.

From authenticated Code build per-opener indexes for discovery order, instance fields,
static elements, computed field sites, and computed static field sites, each in source order.
The computed field indexes include only ClassField sites. Computed method names need no
field-key record.
Record the computed field prefix length at each discovery ordinal, including the terminal
ordinal, so restoration and discovery abandonment select the exact prefix directly.
Validate and bound allocations for the indexes by the existing artifact and opcode
limits. Each index record corresponds to actual decoded elements or an ordinal boundary
and no layout is copied into each constructor's Heap metadata.
Use the indexed range for each operation, without rescanning instructions or traversing
irrelevant elements to recover the selected plan.
A class with no instance fields incurs no additional field traversal on construction,
including when it has static elements.

ClassEnd validates the last discovery ordinal and uses inherited lexical scope exit,
inner name initialization and companion completion. Completion here seals the
constructor and instance plan before entering the synchronous static plan.
Retire the private discovery slot before running any static element.
There is no persisted static-pass cursor.
If static initialization propagates a guest exception, leave the sealed companion
and name in place. The enclosing ClassEnd then completes abruptly through its ordinary
guest completion path.
A discovery failure still uses the inherited Abandoned lifecycle with the name TDZ.
Normal completion pushes only the constructor.

## Internal execution interfaces

Execute elements using an authenticated constructor, its closure captures and compartment,
its verified opener/site and selected home, and an actual receiver Value.
A field entry takes the resolved field key as a private argument.
It runs with undefined new target, no derived binding context and the ordinary
nonlexical receiver. A static block has the same activation model with no key and
the constructor as receiver.
Keep Code and home context rooted during execution.
Nested async and generator functions may be created and invoked normally, including
publishing saved state that retains their own captures; the synthetic entry itself
cannot be resumed from such a state.
Use the internal return or throw completion path and restore the caller frame even on
abrupt completion. No internal entry can be dispatched from a guest Value.

Instance initialization takes the active constructor identity and the receiver,
and walks only its verified instance index.
Hook it after ordinary receiver allocation for explicit and default base constructors,
before entering the explicit constructor's argument, declaration or formal path.
Hook it after superclass return for the default derived route.
In the explicit derived route invoke it after the shared BindThisValue succeeds and
before returning the SuperCall result, including spread and lexical-arrow dispatch.
Use the constructor from the authenticated binding for that route.
A pending or failed bind never starts instance initialization.
The Object passed to the helper may be an admitted exotic, native or guest object.
Attempt the charged inherited own data descriptor definition on the actual receiver;
do not use assignment, compute a fresh receiver, or preflight the define before
executing the initializer.
Retain the ordinary invocation's already authenticated constructor and layout for
the instance helper rather than validating each field as a separate guest call.

## Points and recovery

Keep the inherited constructor companion, its lifecycle bytes, class member point,
saved class forward and reverse points and all frame header layouts.
Introduce these two Execution point families with literal ASCII prefixes and big-endian
integers. A site offset is relative to the owning function's first instruction.

| Prefix | Key suffix | Value |
| --- | --- | --- |
| `script-class-field-key/` | constructor ObjectId, ClassField offset u32 | Exactly one canonical Heap PropertyKey Value, encoded as a String, well-known Symbol or dynamic Symbol. |
| `script-class-element-arrow/` | arrow closure ObjectId | Owning constructor ObjectId, exactly 8 bytes. |

ObjectIds are nonzero and subject to inherited allocation frontier checks.
At selected construction with a nonempty instance plan, check the constructor against
the allocation frontier once before entering its plan.
On restoring a builder whose verified plan has computed fields, perform that proof
once before validating its computed prefix, including when this prefix is empty.
Each proof costs one credit before the bounded frontier lookup, including a cache hit.
An offset has meaning only under the constructor's authenticated enclosing function,
opener, Code and grant.
A field-key point has a 131,073-byte maximum from the existing 65,536-unit String
limit and canonical tag. Check the length before allocation or decoding.
Require exact canonical Value encoding and validate Symbol identities.
The point stores the already converted key, never a raw object or an initializer
value.
A literal key uses its verified String constant and has no point.
Write one computed key point before advancing its field ordinal.
For a Building constructor, only committed fields before saved progress have
points, each required if computed, whether static or instance.
The inherited unique saved builder owner, slot, frame, scope and opener authenticate
that progress.
The selected resume validates precisely the already committed computed keys of that
builder, using its verified prefix, and continues the pending key expression with
inherited Await or Yield state. Never recompute or re-run earlier conversion.
Use one selected point read per computed key in the verified progress prefix.
Cold restoration may release each checked key after validation instead of loading
a buffer of keys. Later use performs its own bounded selected read.
Preformation has no field points.

A sealed constructor keeps its computed instance keys immutably.
Read a single bounded point when visiting each computed field, independently of any
unrelated constructor, previous instances, or static fields.
Temporary computed static keys survive discovery suspension until ClassEnd.
The synchronous pass tracks an in-memory cursor into the verified computed-static-field
index, initially zero.
For a computed static field, read and delete its point and advance that cursor before
executing the initializer or attempting the own definition.
On a guest abrupt exit, visit only the computed-static-field suffix at the cursor and
delete each still-pending point, including when a literal field or block threw.
On discovery abandonment delete each computed field point in the verified ordinal prefix
before releasing the builder owner.
Each cleanup traversal visits one indexed site per charged deletion.
Committed sealed state has no static key points. Committed abandoned state has no
computed key points. No class-level range scan or class-wide payload read is required.
All cleanup, point operations and lifecycle mutations in these paths share the same
delivery overlay.

An arrow using or forwarding a synthetic home retains its ordinary lexical receiver,
home, closure scopes and independently required new-target record.
Create the new arrow point before exposure and forward the same constructor through
intervening inheriting arrows, including on resume.
On formation and selected restoration validate that the verified lexical arrow root is
a synthetic entry with its unique field or block site on the exact constructor opener.
Check the constructor's sealed authority, Code and defining-compartment grant.
Require the constructor's exact capture list as a prefix of the arrow's captures, ending
at the unique class scope allocated for that particular evaluation.
Require the constructor to precede the arrow in allocation order.
Check these associations even when an alternate constructor has the same Code, compartment
and opener. Authenticate capture lists under inherited scope validation.
For a static root, require the existing method-home point and ordinary lexical receiver
both equal the constructor identity.
For an instance root, require the home point to equal the constructor's companion
prototype and the receiver to be an authenticated Object Value, including an admitted
native or exotic replacement receiver.
Base the association on the verified site, constructor companion and captures.
The receiver's current public prototype is immaterial.
The separate arrow point is expected exactly on a home-inheriting arrow with a
synthetic root. No new point is needed for other arrows.
For each arrow that uses or forwards new target, identify its verified new-target root
independently of its home requirement.
If that root is synthetic, require an undefined capture on selected entry, resume and
transfer, including when the arrow does not inherit a home.
Constructor and arrow records retain the respective key Symbol and constructor roots.
Static/instance dispatch and selected arrow restoration validate the exact Code grant
in the defining compartment, using the inherited cache and administrative or guest
grant namespace.

Explicit transfer checks both point families in both directions against the governing
profile, authenticated Code, constructor and arrow roles, mutable saved state and
verified progress. Reject missing, duplicated, surplus, wrong-owner, wrong-site,
noncanonical, active-static and stale points.
Check both directions against inherited builder owner records and saved frame slots.
Validate ordinary nested closures and resumed arrows under their inherited codecs.
A constructor retained after a static throw is sealed under the same checks as one
which completed static evaluation normally. Never resume a static pass on reopen.

## Work

Inherit every earlier opcode and helper debit under the new tuple, including logical
Code loading and the inherited ClassEnd completion.
Debit additions through checked normal `charge` arithmetic before their work.
The ordinary per-op debit covers the three new instructions when executed.
Use these increments, with inherited helper charges applied once for the same action.

| Work | Additional debit |
| --- | --- |
| Discover a field or block | No ordinal surcharge. Use inherited charged ClassKey conversion when present. |
| Visit a static or instance plan entry | One before visiting the verified site, including a block or a field without an initializer. |
| Run a synthetic entry | One for internal call entry. Use the inherited call-depth bound, and apply inherited capture, static block scope, arguments and instruction costs when those actions occur. |
| Define a field | One before the attempted own descriptor definition, plus inherited exotic and descriptor costs not covered by that unit. |
| Field-key point | One per logical bounded lookup, write or delete, including mandatory validation or a missing lookup. Charge one per encoded key byte before staging a write or decoding bytes from a bounded fetch, once per point read or write. A delete has no payload debit and its unit covers visiting the indexed cleanup site. |
| Synthetic arrow origin point | One per logical bounded read, write or delete, including a missing lookup when required. The fixed eight-byte payload has no additional byte charge. |
| Data and authority checks | Use inherited units per compared capture identity and per selected existing class authority check. Use inherited key naming, canonical Symbol validation and String copy rates for the corresponding work outside the point codec. |

Meter the selected recovery prefix per key read under the same schedule.
No heap traversal, computed name evaluation or per-field debit is added to an
unrelated class call or ordinary selected Closure load.
Successful and guest-abrupt operations commit earlier observable effects on the
inherited completion path. Engine, fuel, resource or storage failure aborts the whole
delivery, including reentrant effects, partially staged keys and companion changes.

## Native qualification and supplemental parity

Use native fixtures for every new word, flag and immediate. Include positive byte
controls and mutations of the profile header, private entry role, creation site,
ClassKey ingress, builder progress and arrow root.
The new header following the magic starts
`02 00 25 00 01 00 00 00 00 00 00 00`.
A literal instance ClassField with no initializer and String constant index zero
encodes `7b 00 00 00 00 00 01 00 00 00`.
ClassStaticBlock at entry 1 encodes `7c 01 00 00 00`.
ClassFieldMakeNamed targeting an ordinary function at entry 2 encodes
`7d 02 00 00 00` in a separate fixture.

For the following matched instruction-stream fixture, the root entry forms an anonymous
base class, and the inherited default constructor is entry 1.
Entry 2 is the initializer of literal field `x` with expression `this`.
Entry 3 is an empty static block. The only String constant is `x` at index zero.
Each row below is the complete instruction stream of the indicated function, split
at instruction boundaries.

| Entry | Instruction bytes |
| --- | --- |
| 0 | `3e 00 00 00 00 00 00 00 00 00 00 00 00` · `71 2e 00 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00` · `7b 02 00 00 00 00 01 00 00 00` · `7c 03 00 00 00` · `74` · `2e` · `2f` |
| 1 | `3e 00 00 00 00 00 00 00 00 00 00 00 00` · `10` · `31` |
| 2 | `3e 00 00 00 00 00 00 00 00 00 00 00 00` · `14` · `31` |
| 3 | `3e 00 00 00 00 00 00 00 00 00 00 00 00` · `10` · `31` |

With the code section starting at entry 0, the complete function rows for the
private entries include code range, arity, name, depth, role, legacy flags and
the two empty protection table counts.

| Entry | Function row bytes |
| --- | --- |
| 2 | `40 00 00 00 0f 00 00 00 00 00 00 00 00 00 01 00 01 00 00 00 00 00 00 00 00 00 00 00` |
| 3 | `4f 00 00 00 0f 00 00 00 00 00 00 00 00 00 01 00 02 00 00 00 00 00 00 00 00 00 00 00` |

Run native language and memory witnesses and fresh-process SQLite recovery before
supplemental Wasm. Cover await and yield in a computed key, conversion only once,
nested definition, rejected/injected resume, earlier field key retention, live
synthetic home lookup through resumed arrows and transfer rejection of malformed
class points.
Run base and derived ordering, reentrant static construction, a caught throw with
an escaped constructor, constructor return replacement, exact and one-short work,
and failure injection through all staging and cleanup paths.
Compare prior saved lineages and explicit transfer in both profile directions.
After native acceptance check equivalent Wasm and IndexedDB observations and
bidirectional transfer with SQLite.
