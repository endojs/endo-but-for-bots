---
id: script-arguments-object
kind: registry
target: rust
depends: [arguments-object, intrinsic-manifest-v16, script-binding-patterns, script-arrows, script-generators, script-reflect-call, script-wire-evolution, heap-point-records, checkpoint-store, fuel]
affects: [ARGUMENTS-BINDING-1, ARGUMENTS-SHAPE-1, ARGUMENTS-BRAND-1, ARGUMENTS-METER-1, ARGUMENTS-COMPAT-1, AOT-FORMAT-1, AOT-VERIFY-1, HEAP-RECORDS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Ordinary strict arguments object ABI and work

| Profile | Wire | Goal | Reserved fields | Checkpoint | Delivery schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- | --- |
| 36, ArgumentsObject36 | 2 | 1 | 0 | `36` | `pigiron-script-work-36` | `locked-realm-bootstrap-v16` |
| 36 with retained consumer delivery | 2 | 1 | 0 | `36+consumer-invoke-1` | `pigiron-script-work-36+consumer-invoke-1` | `locked-realm-bootstrap-v16` |

Use inherited wire-2 source and artifact authentication, including the profile in the source
digest. Check the registered tuple before interpreting the artifact or heap. Matching manifests
alone confer no cross-profile compatibility. Keep every profile through 35 readable under its
own row with the exact previous runtime shape, heap layout and work.
Preserve all opcode, function flag, scope, continuation, grant and public Value encodings.
Use inherited consumer invocation, pin codec and adapter contracts.
There is no implicit upgrade or rewrite of existing heap records.

## Binding and creation

Where strict FunctionDeclarationInstantiation calls for an arguments binding, create one fresh
object for each invocation before formal initialization or guest execution in the function.
Use the invoking function's effective internal list, including bound captures, spreads and
Reflect forwarding where used. Its length counts supplied values, including explicit
undefined and surplus arguments. Omitted arguments create no own keys. Preserve exact Values,
including symbols, object references and signed zero.
This applies to admitted ordinary functions, methods, explicit constructors, async functions
and synchronous generators at their existing function instantiation points. Inherit synthesized
default constructor behavior, including direct forwarding and the absence of a guest parameter
body to initialize. Top-level Script, arrows including async arrows, and native calls create
no implicit object of their own. Lexical arrows resolve `arguments` through the ordinary
environment lookup and can capture the same object across turns.
Initialize the implicit strict cell as immutable using the existing cell encoding.
Validate that immutability for both simple and non-simple signatures on generator or
async restore. Preserve the predecessor’s signature-specific checks under profile 35.
A suspended activation keeps its original cell and arguments object through each resume.
Inherit strict early-error and lexical lookup rules and the admitted grammar.

Allocate an extensible ordinary object with the realm's shared Object.prototype as its initial
prototype. Locked intrinsic identities are shared across compartments of that Realm. The
function retains its defining compartment for lexical evaluation. Unmapped property writes,
deletion, descriptors, enumeration, prototype and integrity operations use ordinary semantics.
A default expression can observe or mutate this object, including before later formals
initialize. Those operations do not change the private supplied list used to initialize formal
cells. A rest formal uses its existing fresh dense Array. A formal assignment does not affect
an arguments descriptor and an arguments descriptor assignment does not affect a formal.

Define own properties in this sequence.

| Key | Kind and initial contents | Writable | Enumerable | Configurable |
| --- | --- | --- | --- | --- |
| `length` | Data, actual argument count as Number | yes | no | yes |
| Increasing decimal indices from 0 to count minus one | Data, exact incoming value | yes | yes | yes |
| `Symbol.iterator` | Data, canonical `Array.prototype.values` | yes | no | yes |
| `callee` | Accessor, `ThrowTypeError` for getter and setter | — | no | no |

Ordinary own-key enumeration of a fresh object returns indices in ascending numeric order,
then `length`, then `callee`, then the symbol. Apply the ordinary string and symbol
insertion-order rules after mutation. There is no own `caller` or `prototype` initially.
Setting the length neither deletes indices nor creates them. The inherited Array values
iterator runs against this ordinary receiver. It uses ordinary array-like length and indexed
Get, including later changes and inherited values, under the existing iterator schedule.

Use the existing manifest-v16 ThrowTypeError call and exact identity including the
Function.prototype `arguments` and `caller` getter and setter edges. The thrower is frozen,
inherits Function.prototype, and has only own `length` then `name`, with values 0 and the
empty String. Both are nonwritable, nonenumerable and nonconfigurable.
Its call role is present and always throws a fresh guest TypeError under the inherited native
entry and error rules. Its construct role is absent. Calling either accessor via property
operations, extraction or binding uses the same function. The callee property cannot be
deleted or changed to a different descriptor. Ordinary compatible redefinition still succeeds.
No new native identifier, primordial mutation, global name or authority is introduced.

## Slot, points and transfer

At heap key `01 || object-id:u64be` encode the entire object's metadata record as byte
`1d`. It denotes an ordinary object with a present [[ParameterMap]] slot whose only legal
value is undefined. No payload, scope pointer, per-index alias, secondary brand point or
new object reference tag is defined. An existing ordinary object remains tag `01`.
Stored descriptors, prototype overrides, ordinary index machinery and extensibility use
the existing records, bounds and identity encoding. The tag uses the existing object
allocation and delivery rollback boundary.

Treat the new metadata variant as ordinary throughout generic property, prototype,
extensibility, iteration, enumeration, harden, graph tracing and export/transfer operations.
Apply the same operation-specific eligibility rules as for ordinary objects, including
authority checks that inspect their descriptors. Classify it as neither Array nor a callable
or any native receiver with a different internal brand. Object.prototype.toString uses
`Arguments` as the builtin fallback given slot presence. Preserve ordinary Get of
`Symbol.toStringTag` once on the same receiver, including getter side effects and throws.
A String result, including the empty String, overrides the fallback. Any other result keeps
the fallback. A prototype change, copying keys or descriptors, descriptor deletion and
harden do not transfer or remove the slot.

The touched metadata read is bounded by the inherited object-metadata read bound. For
`1d` require exactly one byte and the new profile feature. Apply the check on native
reopen when the record is reached and in logical checkpoint import under the declared
tuple, including on records outside the new delivery's paths. Apply inherited reference,
descriptor, privacy and access checks. A record-set traversal during import must not become
a scan to read a property or determine the tag in ordinary execution.
A published arguments object always owns its nonconfigurable, nonenumerable callee
accessor with the canonical thrower as both getter and setter. Explicit logical import
and export validate that invariant against the descriptor point of every arguments
metadata record, including unreachable records. Length, index and iterator descriptors
remain mutable and may have been deleted.
On restore of a selected non-arrow activation’s implicit cell, require its immutable,
initialized value to reference a branded arguments object with that callee descriptor.
Debit one credit before this proof, in addition to the inherited binding and reference
checks. The proof needs only the selected object metadata and callee descriptor.
A reference to the canonical thrower or iterator uses the registered manifest native
reference encoding and requires no per-instance intrinsic records. Escaped closure scopes,
Promise captures and ordinary references to the arguments object use their existing
encodings. Use the same tag and identity after cold restart or adapter transfer.
An arguments object can be the value of an admitted endowment.
Using it directly as the endowment bag fails the inherited data-only bag check because
its own nonconfigurable callee property is an accessor.

## Work and rollback

Keep the inherited call, environment, allocation, formal initialization, descriptor lookup,
error, iterator and capture debits. In profile 36 the implicit arguments object creation
phase buys the following work.

| Phase | Credits and order |
| --- | --- |
| Arguments cell | Inherit one credit before creating the implicit cell. |
| Initial length | Debit one before allocation and writing the initial length descriptor. This includes the metadata and allocation counter, with the inherited constant set of ordinary points. |
| Each supplied index | Debit one plus one per started 64 UTF-16 code units if the Value is a primitive String, atomically before forming its key and copying or encoding the Value for its descriptor. |
| Iterator | Debit one before writing its data descriptor. |
| Callee | Debit one before writing its accessor descriptor. |

Reflect list acquisition and string handoff complete under the inherited schedule
before the target creates its own arguments object.
Charge creation once per non-arrow guest activation that needs the implicit binding.
An explicit derived constructor and the invoked explicit base constructor each pay
their own charge. A synthesized forwarding body contributes no implicit object.
Suspension and subsequent resume preserve the charged object.
The per-index credits replace the predecessor's prepaid count debit for descriptor creation.
Repeated primitive strings pay with multiplicity. Use the value's bounded length metadata for
the debit and the existing record ceilings before staging. Native or heap references have
bounded encodings and require no traversal, payload copy or guest effects during creation.
The fresh object uses incremental bounded descriptor and order point work per key, with no
arity-sized additional copy, scan or snapshot during materialization. The inherited producer
bounds for call argument lists and the inherited property/value bounds apply. New ordinary
properties added later are governed by the ordinary object bounds. The writable Number
length property is not trusted for these bounds. There is no additional length-dependent
work at lookup, mutation of a single property, brand check or poison call.

Keep allocation, descriptor installation and binding construction inside the originating
delivery. No guest callback sees a partially initialized object and no construction cursor is
persisted. Fuel and storage failures during creation escape guest catch and follow inherited
rollback, including earlier staged guest writes, jobs and output. A retry starts at the
original delivery frontier with no leaked object, accessor or counter advance.
