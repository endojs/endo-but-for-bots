---
id: script-private-class-elements-abi
kind: registry
target: rust
depends: [private-class-elements, script-private-class-elements, script-public-class-elements-abi, script-wire-evolution, heap-point-records, store, fuel]
affects: [PRIVATECLASS-VERIFY-1, PRIVATECLASS-RECOVER-1, PRIVATECLASS-METER-1, PRIVATECLASS-COMPAT-1, PRIVATECLASS-QUAL-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Private class element ABI

## Compatibility

| Profile | Wire | Goal | Reserved | Checkpoint | Delivery schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- | --- |
| 38, PrivateClassElements38 | 2 | 1 | 0 | `38` | `pigiron-script-work-38` | `locked-realm-bootstrap-v16` |
| 38 with retained consumer delivery | 2 | 1 | 0 | `38+consumer-invoke-1` | `pigiron-script-work-38+consumer-invoke-1` | `locked-realm-bootstrap-v16` |

Use exact tuple selection in provisioning, artifact admission, reopen and explicit
transfer. Keep the section structure, entry rows, source and Code identity, profile
37 synthetic entry roles, closure and frame header formats and consumer protocol.
The new instructions and point meanings apply only under profile 38.
Preserve all earlier row bytes, semantics, grants and schedules.
The header after the magic starts `02 00 26 00 01 00 00 00 00 00 00 00`.

## Instructions

All instruction integers are little-endian.
Every `name` is one plus the constant-table index of a String whose UTF-16 units are
a canonical decoded PrivateIdentifier StringValue, including the leading hash.
Reject zero, non-String constants and strings with invalid identifier code points,
including fabricated spellings that could not be produced by the lexer.
Declaration names must satisfy the reserved-name rule.

| Byte | Instruction and operands | Normal result |
| --- | --- | --- |
| `7e` | ClassPrivateMethod: member entry u32, static u8, name u32 | Commit one private method or accessor half at the current discovery ordinal. |
| `7f` | ClassPrivateField: initializer entry u32, static u8, name u32 | Commit one private field at the current discovery ordinal. Zero initializer denotes absent. |
| `80` | PrivateGet: name u32 | Consume receiver and push its private value. |
| `81` | PrivateSet: name u32, mode u8 | Mode 0 consumes receiver then assigned Value in stack order and pushes assigned Value. Mode 1 consumes assigned Value then receiver and pushes nothing. |
| `82` | PrivateIn: name u32 | Consume the right-hand Value and push the brand test result. |
| `83` | PrivateUpdate: name u32, mode u8 | Consume receiver, perform one get, inherited numeric update and one set, then push the inherited prefix or postfix result. |

Static is exactly zero or one. Method kind uses the inherited ClassMethod function
entry flags, including the getter/setter and generator/async combinations admitted
by the inherited method proof.
PrivateUpdate uses the inherited numeric update procedure.
Its mode is exactly 0 prefix increment, 1 prefix decrement, 2 postfix increment
or 3 postfix decrement.
PrivateSet mode 1 is the reversed-order assignment form for iteration assignment
entry, analogous to ForOfSetMember.
For compound assignment or a call, duplicate the ordinary receiver before PrivateGet.
The surviving receiver is used after RHS evaluation for PrivateSet or before
inherited Call or spread/tag dispatch. There is no private Reference, description
or name identity in an operand or in a saved operand codec.
Any admitted syntax that retains a member reference over suspension retains the
ordinary receiver Value and uses the verified use site on resume.
Normal inherited stack and protected-region checks apply to every new operation.

A literal private instance field with an absent initializer and name constant index
zero encodes `7f 00 00 00 00 00 01 00 00 00`.
A private static method at entry 2 with name constant index one encodes
`7e 02 00 00 00 01 02 00 00 00`.
Name constant index zero gives these access examples:
`80 01 00 00 00`, `81 01 00 00 00 00`, `81 01 00 00 00 01`,
`82 01 00 00 00` and `83 01 00 00 00 00`.

## Code proofs and indexes

Before reachability analysis validate all class intervals and creation paths,
including unreachable code. Associate ClassPrivateMethod and ClassPrivateField
with the innermost formed class, in the class's existing sequential discovery
ordinal. They accept no ClassKey operand.
Apply the ClassMethod member-role and home checks to private methods.
Use the inherited class-member companion with a ClassPrivateMethod site.
A private field uses the existing role-1 synthetic field entry, the same injective
entry ownership proof and the same named-evaluation instructions.
When manufacturing a public function name inside that entry, use the verified
StringValue of the private description. This string enters the ordinary name
algorithm only, never a public field-key point or private access operand.

Assign each class's distinct private declarations local zero-based u32 ordinals
by first occurrence in discovery order. A paired accessor's second half reuses
its ordinal. Build indexes for the canonical description, declaration kind and
static flag, selected method or accessor-half site offsets, and the source-order
static and instance method/accessor additions. Index field plans in source order
with both private and public fields, and keep static blocks in their existing pass.
Use one ordered method-half array per class and store only its prefix end index
at each discovery ordinal boundary.
Retain the computed-public-key indexes and prefix end indexes from profile 37.
Index storage is linear in the decoded instructions and their operand data.
No index ranges across unrelated classes. Count index storage and memory
against the inherited artifact and opcode bounds using checked arithmetic.

Propagate a static private owner chain through the verified program independently
of public name environments, derived receiver inheritance and method homes.
A chain component identifies the defining entry and opener offset of a class.
Start the Script with an empty chain.
For a nonempty private declaration set, push its class component for formed-body
discovery, including computed key code, with the enclosing chain intact.
Do not push the new component for preformation heritage.
The explicit constructor, all method entries and the synthetic field and block
entries inherit the formed body's chain. Nested ordinary function
entries, parameter initializers, generator and async entries and arrow entries
inherit the chain of their creation.
Every ordinary creation edge, including hoisted declarations and NamedEvaluation,
must select a compatible unique ordered chain and a compatible lexical capture
projection for its target entry, even if the creator is unreachable.
Compute physical capture projections from verified creation sites, the class
scope position in the enclosing activation, and inherited scope layout including
the distinction between materialized and empty slots in capture encoding.
Validate exact ordered private-owner and scope layout at joins.
Reject ambiguous, cyclic or inconsistent lexical ownership. No runtime search
by private spelling, traversal by public prototype or lookup by the invoking
compartment is permitted.
Each access instruction must identify a nearest lexically declared description.
Index its exact private owner, capture position and private ordinal.
The verifier checks private scopes even when an activation retains them only to
create descendant functions. No new flag marks a guest Function as having
permission to obtain those scopes from another source.

A name identity is the pair (class scope ObjectId, private ordinal).
Only formation of the actual class scope can generate that identity.
The inherited class scope is allocated fresh on every evaluation, including an
anonymous class. Before executing its formed body, stage its scope authority
link whenever it declares at least one private name.
No separate allocation, Value or guest-observable object represents a private name.
Before formation, the scope reserved for the new class is visible only through
the inherited public scope rules. Its unused private identities cannot escape.
An empty private declaration set has no scope authority link.

## Authoritative points

The following points are in the Execution space. Concatenate the literal ASCII
prefix with the declared fields. Integers and ObjectIds in keys and values are
big-endian, ObjectIds are nonzero, and each offset is relative to the owning
function's first instruction.

| Prefix | Key suffix | Value |
| --- | --- | --- |
| `script-private-class-scope/` | class scope ObjectId | constructor ObjectId, abandonment ordinal u32. Exactly 12 bytes. |
| `script-private-class-method/` | class scope ObjectId, ClassPrivateMethod site offset u32 | method or accessor-half ObjectId. Exactly 8 bytes. |
| `script-private-element/` | receiver encoding length u16, receiver encoding, class scope ObjectId, private ordinal u32 | Tag 0 followed by one canonical Heap Value for a field. Tag 1 alone for a method. Tag 2 alone for an accessor. |

The abandonment ordinal is `ff ff ff ff` for a Building or Complete
constructor. For Abandoned it equals the number of committed discovery elements.
Record the actual verified progress as part of abandonment in the same overlay.
A Building constructor requires exactly its committed private method prefix
according to its live builder state or authenticated saved owner.
An Abandoned constructor retains exactly its committed method prefix, and none
of its private elements are installed. Retain the authority point and method
references even when an escaped closure is the only available way to observe
that class's private environment. A Complete constructor has all its method
points and no saved builder owner.
The plan point and the class-member companion must agree in both directions.
A formed constructor's private scope authority points back to its exact scope
and supplies the inherited authenticated Code, compartment, prototype, defining
opener, lifecycle and capture association. Its last capture must equal the scope
in the key.
A method-half point names the callable produced at the exact site with exact
role, home and capture list. A valid private method invocation requires the
Complete constructor, its same-site plan link and inherited callable authority.
Normal exposed closures from keys may use the lexical scope under the Building
and Abandoned states without granting the incomplete constructor or its members
ordinary dispatch authority.
For each formed Building constructor with private names, keep one VM-local live
owner index entry keyed by its scope ObjectId, with constructor, defining entry
and opener, and the exact owning activation and builder slot.
Register it after fresh formation or successful builder restore and release it
when the slot seals, abandons or becomes saved.
Allow at most one entry per live builder.
Bound the total by the inherited call-depth limit times the per-activation
combined private and protected region limit, using checked arithmetic.
The index holds no separate progress cursor.
Preserve the index across nested guest calls and reentrant native-to-guest calls
while the owning activation is still on the stack.
A selected lookup examines the index directly, including when the owner is in
an ancestor activation or a caller's class discovery. Validate the recorded
owner against the indexed slot and current authority without walking the stack.
If the live entry is absent for a Building constructor, require its unique
saved owner and verifier-selected slot through the inherited bounded owner path.
Read just the selected saved frame header, slot and needed scope prefix and
authority points. A saved-owner lookup authenticates that slot without loading
its unrelated operand or builder payloads.
Avoid recursive scope or owner proof when validating an already selected owner
or its captures.
A saved owner authenticates the suspended callee's allocation frontier, Closure and
its exact plain or method function object kind selected by the verified entry.
Check for conflicting Compartment-constructor, resolver and Promise callback brands
with bounded absence reads.
A non-arrow callee must also lack an arrow receiver point.
Charge before each point read, including a missing or malformed point.
Selected owner authentication uses neither the callee's mutable public prototype
nor the receiver Value of an async arrow.
Actual callee dispatch and activation restore apply the inherited execution checks.

The receiver encoding is the canonical Heap Value encoding of an Object or
Native Object. Use the nine-byte Object Value for an allocated receiver.
Normalize a manifest Native to the actual canonical Native used by the locked
manifest (including legacy aliases) before Heap Value encoding. Require
manifest admission and normalize identically in every compartment.
For a host-backed Native with an allocated authority, retain its canonical
admitted Native encoding and existing authority identity validation.
The receiver encoding is at most 130 bytes, from the inherited manifest
reference bound of two tag bytes and 128 name bytes. Other admitted fixed
Native encodings fit within that bound.
The two-byte receiver length is exact and excludes itself.
Check that the receiver has the inherited valid allocation or native identity.
Require canonical encoding and reject alias spellings that encode the same
identity differently. There is no public object override or intrinsic descriptor
serialization in this path.

The element value is at most 131,074 bytes, including its tag, from the existing
65,536-code-unit String Value bound.
Reject trailing bytes, illegal tags, mismatched declaration kind, noncanonical
Values, dangling references and impossible lifecycle or static receiver.
An instance receiver need only be a valid Object. Its public shape, native
descriptor set, compartment and prototype do not constrain it.
Only the owning class constructor ObjectId is a valid receiver for a static
declaration. A method or accessor point uses its declaration's selected method
plan points and stores no duplicate reference.
A field point containing undefined uses its ordinary Value tag and represents
a present member. No empty sentinel means absence.
Private field writes replace only the field value and never change its identity.
Require Complete authority for every stored private element.
A lookup through an authenticated Building or Abandoned lexical environment can
return absence, but a present element for that environment is corruption.
Static fields and instance fields may legitimately be absent in committed state
after a throwing initializer.
Every sealed constructor has all its static private methods and accessors before
any guest code in the static pass can act.
The complete constructor and its static method/accessor attachments commit together.
A selected access by a Complete environment to a static method or accessor on
its own constructor requires the corresponding element tag. Missing data at
that point is corruption. Access using an unrelated receiver still sees ordinary
absence. A preexisting private static method tag during fresh ClassEnd is
corruption.

## Point byte fixtures

Use a synthetic selected graph with class scope ID 2, constructor ID 3,
private method closure ID 4, private method site offset `0x23` and allocated
receiver ID 5. The field has ordinal zero and the method has ordinal one.
The key bytes below follow each family's ASCII prefix.

| Point | Hex key suffix | Hex value |
| --- | --- | --- |
| Complete scope authority | `00 00 00 00 00 00 00 02` | `00 00 00 00 00 00 00 03 ff ff ff ff` |
| Abandoned scope authority at ordinal two | `00 00 00 00 00 00 00 02` | `00 00 00 00 00 00 00 03 00 00 00 02` |
| Method site | `00 00 00 00 00 00 00 02 00 00 00 23` | `00 00 00 00 00 00 00 04` |
| Heap receiver with present undefined | `00 09 06 00 00 00 00 00 00 00 05 00 00 00 00 00 00 00 02 00 00 00 00` | `00 00` |
| Native Map receiver method | `00 02 07 01 00 00 00 00 00 00 00 02 00 00 00 01` | `01` |

Treat the projections as codec fixtures. A valid Abandoned graph has no
receiver points. Apply inherited canonical Value encodings to different field
Values, including runtime Symbols and Native and Heap Object references.
A long-form manifest reference with tag and selector `07 11` followed by
ASCII `Map` is not a canonical key for the compact Native Map receiver.

## Execution, selected recovery and transfer

Discovery allocates and creates a PrivateMethod function through the inherited
method, home, capture and function-name machinery, writes its companion and
plan point, and advances its verified ordinal. No private methods or accessors
are visible on a receiver during discovery.
ClassEnd follows the inherited sealing and named binding steps, installs the
private static method/accessor plan in first-half source order, and starts the
existing static pass. Grouping accessor halves uses the verified indexes and
executes no guest callback.
For instance initialization, install the instance method/accessor plan in
first-half source order before the shared field list. Read only the selected
constructor's plan and use the authenticated constructor already retained by
the construction path.
At each addition, select the exact receiver/name point and use the normal
duplicate check before the write. In a field, execute its initializer before
this attempt. A method or accessor point contains only a tag, so attachment
does not need to copy or decode the callable points.
Private access uses the exact dynamic lexical class scope from the verified
capture position. Validate it against the frame or closure and the scope
authority link, and require the constructor captures to match the appropriate
prefix of the activation through the owner's scope.
Authenticate the owner and receiver before using a point. A successful
PrivateIn needs only the selected element point and its declaration proof.
A method read or accessor call also reads that declaration's selected half
point and validates its callable; a missing accessor half is known from Code.
Use the inherited ordinary call, receiver and completion path for accessor
invocation. Charge its ordinary work once.

On suspension save or restore the existing frame, builder and closure formats
preserve the captured class scope identities. Verify the private projection
against exact Code, current frame and the inherited ordered scope identities
before dispatch. Validate the already committed private method-half points
of a restored builder with the indexed prefix, without validating unrelated
class plans. Match a restored preformation slot with the heritage projection,
which does not claim that slot as a private owner.
Retain validity of the lexical capture when a caught exception abandons
discovery while the closure survives. No discarded initializer or abandoned
definition is reexecuted at restore. Native and Heap receiver keys and method
roots are stable across cold reopen and transfers.

Transfer enumerates these namespaces and validates both directions against
the governing tuple, callable roles, mandatory scope/plan relationships,
site maps, captured scope projection, grants, saved owner and progress,
receiver identities and point payloads before publication.
Reject orphan, missing required, duplicate, surplus, unknown-prefix variant,
wrong-space, wrong-lifecycle, wrong-capture, wrong-owner, wrong-site and
wrong-static-receiver data.
A private instance plan with at least one method/accessor has either all its
method/accessor tags on a selected instance or none. Valid stamping provides
no guest callback between these additions, and a repeated stamp encounters the
first duplicate before writing any additional method tag.
Require that all methods/accessors for that class and receiver are present
when an instance field of the same class is present.
For each stamped Object and lexical class, any installed private instance fields
form a prefix of its private instance field sites, ignoring intervening public
fields. A failure from an earlier public field can prevent all subsequent
private field additions.
A transfer of Complete class state requires every static method/accessor tag
and a prefix of private static fields. Closure and plan Values and key identities
are durable roots, including the Native authority where one is present.
Corrupt state fails through inherited execution or transfer failure before
exposing selected guest operation results. Normal open remains lazy.

## Work

Inherit the profile 37 rates, including existing ClassEnd and own public field
costs. Use ordinary checked fuel accounting before work. Charge each distinct
action once, even when invoked through a helper. A read below means a logical
bounded read, including cache hits and missing points.

| Work | Additional debit |
| --- | --- |
| Each executed new instruction | Ordinary one instruction debit. |
| Private declaration discovery | Use inherited method formation, naming, home and closure costs for a method. Use one plan point write and the inherited member companion write. A private field declaration has no extra discovery cost. |
| Private method or accessor plan addition | One per combined indexed element before visiting it, one receiver element read and one conditional put. At most one read is needed for duplicate checking, with no inherited public descriptor debit. |
| Private field initialization | Inherited plan-visit and synthetic entry costs, plus one receiver element read and one conditional put after initializer completion. No public own descriptor debit. |
| Selected private access | One indexed owner selection per operation, then selected class, capture and element reads under the point rates. Use inherited coercion, numeric update or guest invocation charges only for the work performed. A fused update performs one owner and receiver authentication and two selected element reads, one before each operation so reentrant access does not reuse a stale field Value. |
| Live owner index | One per logical register, lookup (including a miss) or release. Keep existing proof charges for any selected saved-owner points. |
| Scope and method plan points | One per read or mutation, including formation, abandonment and selected restore. Fixed values have no byte surcharge. |
| Receiver element point | One per read or mutation. One per encoded byte of a field payload, excluding its private element tag, for each successful bounded fetch or staged put, before decoding or staging. Method and accessor tags have no byte surcharge. |
| Class and receiver authority | Inherited one per compared capture and existing selected authority read, including the receiver frontier/object check when required. Reuse matching exact authentication already performed within the same operation. Canonical Native key selection is bounded by the pinned manifest. |

Charge recovery's checked private method prefix once per selected scope, using one
read per method point and inherited selected callable authority checks.
The largest receiver key, field record and per-point auth work are bounded.
Name access does not enumerate receiver points, other class names, other
constructors, properties or manifest objects. Cold and warm access use the same
logical charges. Guest throws may commit earlier changes. Fuel, resource,
storage and other engine failures roll back the inherited whole delivery,
including new writes and reentrant changes.
