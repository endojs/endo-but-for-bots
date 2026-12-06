---
id: native-reclamation-roots
kind: registry
target: rust
depends: [heap, store, heap-reclamation, bigint-guest-objects]
affects: [RECLAIM-LIVE-1, RECLAIM-RETAIN-1, RECLAIM-DEAD-1, RECLAIM-BOUNDS-1, RECLAIM-RACE-1, RECLAIM-COMPAT-1]
---

# Native checkpoint root and edge inventory

A root is a durable authority or live execution obligation independent of incoming guest
references. A companion belongs to a selected identity or record family and preserves its
behavior or validity. Decode keys and values under the selected checkpoint tuple.
Native implementation review accounts for each key pattern and reference-bearing field,
including selected records serving dual roles as validation links and data.
Qualifying a tuple requires an exhaustive classifier over the logical key encoders and value
decoders used by that tuple. Classify each admitted namespace and key shape by root status,
owner, edge direction, companions, profile guards and whether unknown or malformed inputs
prevent safe removal. Cover variable payload variants as well as fixed tags.
Use record writers and decoders as the authority and compare their coverage with the transfer
validators and real checkpoint inventories. Passing transfer validation alone does not
establish coverage of all edge-bearing records.
Record the classifier coverage alongside the tuple qualification.

## Roots and durable obligations

| Root or obligation | Retention |
| --- | --- |
| Explicit named heap roots and realm roots | Retain each value with its type and scope. Retain the selected realm or compartment global, global lexical and variable binding state, guest receiver and constructor identities where applicable, mutable intrinsic state, and their authority and brand indexes. Preserve committed compartment registrations even if a guest dropped its receiver. |
| [Trusted execution admissions](script-compartments.md) | Retain every active grant's binding, scope, and verified artifact bytes or authorized immutable content reference, even if no closure refers to the artifact. Preserve provisioned legacy numeric grants that the format permits before the corresponding global is created. Preserve the separate guest-compartment grant namespace and its receiver validation. Retain host-authorized code admission independently of an executable's process cache. |
| [Consumer authority](consumer-message-delivery.md) | Retain every valid pin, its origin and home bindings, resolver function, target promise, gate and required role or validation records. Retain enrollment, pin issuance and allocation floors after retirement. Keep other authorized roots independent of a removed pin. Raw IDs, tokens for retired pins and unpublished receipts confer no authority. |
| Registered identities | Retain observable Symbol registry mappings, metadata and descriptions, and canonical manifest identities. A fresh symbol with equal description is a distinct identity and ordinary edge target. Preserve identity maps required by the profile, including [realm template sites and frozen cooked and raw Arrays](script-template-literals.md). A template site's artifact and effective executable coordinates remain available for validation. |
| Retained execution | Retain active persisted async roots and their frame, awaited Promise, result capability, owner and all reachable execution state. Preserve independently admitted delivery, resolver and continuation links the consumer can use in a later input. Runnable queues are empty at the committed quiescent boundary. A suspended generator is owned by the reachable generator unless independently covered by an admitted execution obligation. A consumed activation's owner index gives no independent root. |
| Protocol state | Retain compatibility, lineage, head, consumer bytes, input frontier, retained batches, uniqueness frontiers and allocation state under their contracts. Consumer-directed output batches, scalar payload copies and bookkeeping have no heap edges. The engine maintains execution obligations and respects explicit consumer authority records. The consumer owns disposition of retained outputs and retirement of pins. Older snapshots and backups obey snapshot and authority rules independently of the current graph. |

Object bodies, execution-table entries, index leaves, unused artifact bodies and stale cache
entries have only the liveness assigned by their actual roles.
An embedding that exposes additional durable references documents their roots before enabling
maintenance for that combination.

## Strong edges and companions

| Selected owner | Closure of the live set |
| --- | --- |
| Ordinary object, environment and callable | Follow prototypes, own keys including Symbol keys, descriptor values and accessors, environment parent and bindings, aliased parameter slots, closure context, method home, code and intrinsic identity, bound target, receiver and arguments, and lexical receiver or new-target captures. Keep descriptors, integrity and order points, realm and endowment home and operation associations, boxed data, and admitted exotic record state. |
| Arrays, buffers and native iterators | Follow present elements, view backing storage and shared identities, iterator source and state, enumerator current object, proof, cursor, and any retained de-duplication keys. Keep required buffer chunks and view metadata, iterator modes, completion state, and inherited index companions. |
| Strong Map and Set | Follow active Map keys and values and active Set members, including identities encoded in point keys or order entries. Follow each iterator's persisted collection reference and other applicable saved state. Retain required order, cursor, index and point metadata. Deleted entries do not establish strong guest edges merely because order or index history remains. Preserve live iteration order and fuel accounting. |
| Promise, reaction, resolver or combinator | Follow settled result, pending reactions and handlers, capability targets and gates, combinator or bridge state and saved values, finally and close state, and exact associations needed for ordering and validation. A Promise, capability, gate, argument cell or Script association record has only the roots and incoming edges assigned by its role. |
| Saved activation or generator | Follow receiver, retained environment and Code, operand stack, pending and saved completions, assignment references, access and call authority, builder objects, loop/delegate and iterator state, close/step state and restored slots. Associated owner indexes and frame metadata agree. Exhausted generators retain their observable identity and phase. |
| Public and private class state | Follow reachable constructors, prototypes, method homes and callables, saved new-target values, private scope authorities, class plans and live builder owners. A live receiver retains its installed private elements and their required scope and method links. A scope does not retain every instance merely because its name appears in a receiver's private point key. Retain the required authority and declared method prefix of a Building or Abandoned class with an escaped scope. |
| Retained identities and indexes | Retain canonical points and validation companions across Root, Heap, Execution, Code and Allocation wherever the tuple places them. Reverse indexes belong to the records they index unless a specified admitted authority makes the index an independent root. |

## Native aliases and owned points

Classify identity aliases by decoded type, namespace, owner and direction, independent of
their shared numeric payloads. For example, an async Root entry and its Execution frame and
slots represent one activation obligation, whereas a generator frame follows its generator.
A closure and its method home, a reverse builder index and its owner, and a Promise resolver
and its shared gate have distinct roles even when they are validated together. A Symbol
registry entry selects the registered Symbol identity, while description equality alone gives
no path to a fresh Symbol.

Map and Set canonical entry keys, order keys, and generation or mask points describe one
collection's contents and iteration position. Use active membership and required iterator
state to classify their edges. Resolve a packed Set mask to its logical slots before
classifying it, including escaped slots stored separately. Charge logical points and native
pack and spill work under their respective accounting rules.

### Format 57 BigInt wrapper ownership

An offline native source adapter may qualify the exact layout-3 tuples `57` and
`57+consumer-invoke-1` separately, using each tuple's committed-head proof and the
profile 57 manifest.
The [bounded logical inventory](native-logical-inventory.md) admits both 56 tuples and both
57 tuples. Hold one source lineage, path, layout and complete head across an unbroken
walk and all selected validation probes.
Use the logical Set walk for both tuples and include the consumer's admitted authority roots
for the consumer tuple.
The format 16 projection workspace and compact receipts retain their existing wire contracts.
The generic strong marker consumes the adapter's validated roots and adjacency.

The wrapper object header is exactly byte `22` at a Heap object key consisting of tag `01`
and a nonzero eight-byte big-endian object identity.
The object owns exactly one immutable companion at the Execution key
`script-bigint-wrapper/` followed by the same eight identity bytes.
Use the runtime wrapper key constructor and BigInt codec.
The companion body is a single tag `0d` followed by the canonical signed-magnitude BigInt
payload, at most 131,073 bytes including the tag.
A marked wrapper retains its header, owned scalar and ordinary object graph, including any
explicit prototype override and property references.
The owned scalar supplies no root or outgoing guest identity edge.
Equal payloads do not alias, and an independently seen companion does not mark its owner.

Check both directions before reporting a complete projection, even for an unmarked wrapper.
Every wrapper header requires its exact companion, and every key bearing the reserved
companion prefix requires the Execution namespace, exact nonzero owner spelling, and
matching wrapper header.
Check the owner against the committed object allocation frontier.
Reject missing companions, orphan companions, wrong owner brands or namespaces, malformed
addresses or headers, wrong Value tags, oversized bodies and noncanonical payloads.
Within a scan, an inconsistent duplicate logical point also blocks completion.
For a bounded probe, check framing and width before materializing the body and admit decode
work under the logical budget.
If funds are insufficient, defer without installing verified evidence or advancing past the
unchecked obligation.
Corruption, a stale head and unclassified inherited families block complete negative
reachability evidence.
The profile 57 adapter needs coverage of inherited record and root roles as well as this
addition before it can claim a complete strong graph.
Applying this wrapper rule alone supplies no reclamation or sweep authority.

Qualification uses fresh base and consumer checkpoints with a rooted wrapper, an unrooted
equal-valued wrapper, and an ordinary property edge from a live wrapper.
Compare exact live ownership with the enumerated points, including canonical zero and a
maximum-width slot. Exercise each malformed ownership direction, including unreachable
orphans, and compare exact and one-short logical grants and stale-head behavior.
Keep the predecessor tuple admission and observations unchanged.

## Conditional edges

In a profile that admits WeakSet and WeakMap, a reachable WeakSet's key and reachable
WeakMap's key are weak. From the strong closure, repeatedly retain a reachable WeakMap entry's
value if its key is already live. Propagate strong edges from each added value and continue
until no entry adds reachable state. Neither an unreachable map nor a value reachable only
through its own entry establishes the relevant path. Apply this rule to every admitted key
kind, including an unregistered symbol where supported.
At logical clearing, dead keys lose membership.
Manifest-backed identities follow the profile's key admissibility rules.

Profiles exposing neither weak collection supply evidence for the strong-edge contract.
A profile exposing weak collections qualifies the fixed-point and membership checks before
advertising reclamation.
The [FinalizationRegistry contract](../nodes/finalization-registry.md) supplies separate
release requirements for registration edges and cleanup state.
Any future reclamation support for a tuple that admits registries must qualify those
record roles and edges before permitting deletion.

## Storage retention between logical inputs

Compute two results for the same authenticated state.
The first answers which guest identities are live for a logical GC at this boundary.
Start with the semantic roots and follow strong and conditional edges to a fixed point.
Eligibility indexes, token rows, reverse owners and the existence of stored records
supply no additional semantic roots.

The second answers which records must remain usable if the next input is **not** GC.
Start with the live graph, protocol obligations and every still-eligible registration.
For each such registration retain its owner, callback, home realm, closure, held aliases,
order, unregister state and the validation and history records needed to select it.
Follow strong paths from these additional identities too.
Whenever both a WeakMap and a key are accessible through any combination of those
paths and the live graph, preserve that entry and follow its value.
Repeat to a fixed point, including paths through other registries.
Keep corresponding WeakSet membership without deriving a path to a key from the set.
A callback can publish a path to its holding or use it to unregister another cell.

Preserve each remaining weak relationship until its authorized removal, including
an active target, a present token and their distinct incidences even when they alias.
Keep the exact endpoint records and companions required by the admitted codecs.
For instance, if validation requires a real issued object header, retaining just
its number fails validation. Follow mandatory validation dependencies transitively.
Keep these dependencies separate from paths accessible to guest code.
An index or a cycle of references entirely inside an otherwise removable component
does not on its own justify retaining that component.
The tuple must enumerate its obligations and the transitions that discharge each one.

For the next logical GC start from the first result on its exact input state.
Do not seed it with the second result. A previously eligible owner can now die.
After any authorized edit recompute or repair both results before relying on them.
The [paired qualification case](native-reclamation-checks.md#pending-callback-and-weak-identity)
distinguishes dropping pending work from inadvertently keeping a dead owner live.

## Read-only format 16 classifier coverage

The native point diagnostic accepts the plain format 16 tuple and describes the local role
of a point already read from one selected checkpoint.
This coverage is partial and certifies no reclamation tuple.
An unclassified result identifies a coverage gap even when the input point is valid.
A classified point still needs cross-record checks.
For example, the method home must exist with the required object kind, and each pending frame
must agree with its owner reaction, verified code and exact slot inventory.

| Classified logical point | Decoder and writer evidence | Local role |
| --- | --- | --- |
| Root `heap:` followed by a UTF-8 name | `Heap::set_root`, `Heap::read_value` and `decode_value_for_profile` | Independent root, with object, endowment or canonical intrinsic and Symbol identity when present. |
| Allocation `object` | `Heap::next_object_allocation` and `u64_record` | Monotone object identity floor. |
| Heap object header with the ordinary-object variant | `object_change` and `Object::decode` | The ordinary object identity. Companion roles are classified at their own points. |
| Heap string property descriptor | `property_key` and `OwnProperty::decode` | Owned by the receiver. The stored value or each present accessor is an outgoing edge when it names an identity. |
| Root `script-async/` and Execution `script-async-frame/` | `root_key`, `frame_key`, `check_root_marker` and `decode_async_header` in the continuation codec | The active root keeps the frame. The committed header refers to its artifact, callee, home, global, result capability, awaited Promise and specific pending reaction. The traversal also uses the header to select indexed scopes and values. |
| Execution `script-async-scope/` and `script-async-value/` | `scope_key`, `value_key` and the scope and value decoders in the continuation codec | The [bounded slot candidate diagnostic](native-reclamation-frame-slot-candidates.md) exposes local owners, indices and references. Validated frame membership selects the scopes, receiver, current completion, operands and saved completions. A populated scope slot selects an ordinary object. A value slot selects its stored identity when present. |
| Allocation `script-for-in` and Execution for-in cursor, snapshot, visit and seen points | `ForInCursor::decode`, the enumeration key constructors and name codec in `heap/for_in.rs` | Preserve the issued identity floor. A suspended frame selects its cursor, which follows its current object and the matching scalar names and membership points. |
| Execution `script-method-home/` | `method_home_key` and `decode_method_home` | Owned by the homed callable and directed to its home object. |
| Execution Promise state, reaction and gate | `decode_promise_state`, `decode_reaction` and `decode_resolver_gate` | A Promise owns its state and active ordered reactions. A selected gate retains its scalar state. |
| Execution `script-promise-value/`, `script-promise-capability/` and `script-resolver/` | `decode_promise_value`, `CapabilityFields::decode`, `check_capability_pair` and `ResolverSlots::decode` | Value cells and capabilities are selected by typed incoming references. A resolver function owns its resolver slots. |

### Format 16 ordinary object, callable and realm graph

The following directions apply to the plain format 16 tuple and use its manifest.
A numeric compartment ID, an object ID, and an artifact digest represent different identities.
The host compartment number may be zero, whereas a guest registration uses a nonzero number.
The guest compartment allocation point is retained as a descending allocation frontier.

| Point family and authority | Owner and edges |
| --- | --- |
| Root `script-global/` | Independent realm registration selecting the compartment and its global object. |
| Root `script-guest/` | Independent guest registration selecting the same compartment and its branded receiver. |
| Root `script-global-identity/` | Validation marker owned by the selected global object. The reverse marker does not independently retain an object. |
| Heap receiver brand (14) and constructor marker (15) | The receiver owns its brand, which selects its compartment and global. The callable owns its constructor marker. Validate the brand against the two registration records. |
| Execution `script-lexical/`, `script-scope/` and `script-function-name/` | Compartment-owned lexical cells and scoped object-owned cells select their stored value when initialized. The global function-name marker is compartment-owned and retains no separate value. Variable bindings in global descriptors follow the global object. |
| Execution `script-closure/` and `script-arrow-this/` | The callable owns the closure, which selects the artifact, compartment, global and captured scope objects. The effective function coordinate selects an entry of that artifact, with no separate point. The captured receiver and method home are separate callable-owned edges. |
| Execution `script-bound-function/` | The callable owns its argument-count and byte-count header and distinctly numbered target, receiver and argument records. Every stored capture selects its decoded value. |
| Execution `script-endowment-home/` | The endowment identity owns the home association, carrying its key tag and its compartment target. The pair of identity and tag identifies the endowment value. The association confers no authority independent of an incoming reference. |
| Execution `admit:` and `admit-guest:` | Admissions are independent roots selecting the Code digest. Numeric admission can precede provisioning and has no required target object. Guest admission selects its registered guest compartment and requires the matching receiver and global. |
| Code content address | The digest selects a verified format 16 artifact body. The body has no edge to a heap allocation. Bytecode coordinates and manifest constants do not root guest heap objects. |
| Heap descriptor, prototype override, property shape and integrity | The object owns its string descriptors, species and other well-known Symbol descriptors, dense shape count and slots, reverse positions, Enumerable projections, extensibility and array-length integrity markers. Only descriptors, manifest Symbol keys and non-null prototype overrides carry identity targets. Slot and position points encode the same key as the selected descriptor and do not create an independent membership edge. |
| Heap object headers | The object owns its header. Most header payloads are scalar metadata. A Uint8Array header selects its backing ArrayBuffer. Formats introducing new header variants qualify those variants separately. |

An admission names the source hash in its key and the artifact digest in its value.
A content-addressed Code point matches the hash of its bytes and its profile, and the
admitted artifact must also match the source hash carried by its grant.

A read-only traversal over the classified portion of a coherent inventory can establish
positive paths from roots through selected objects, compartments, artifacts and their owned
records. The awaited Promise in an active async header selects the matching Promise-kind
heap object and its ordinary properties independently of reaction agreement.
Frame traversal checks each classified slot's index and value encoding against its owner header.
Matching the reaction alone cannot resolve the header.
The ordinary async frame checks below also establish the verified site and exact slot inventory.
It may report which points it reached and which points remain unresolved.
Unknown point families, execution edges awaiting verification, and unresolved references prevent
interpreting unreached points as dead or using the traversal as removal authority.
The diagnostic does not add work to ordinary open or wake and has no reclamation allowance
or physical I/O qualification.

The history fixture discovers cycle and pending root keys independently and reads their records
through the native snapshot API.
The standalone point diagnostic reports the persisted receiver slot as unclassified.
The traversal follows sole-path witnesses through the receiver, scope, operand, current
completion and saved completion slots.
It compares hits and misses with the native diagnostic counters.
The point classifier itself performs no storage operations.
Those counters report record hits and bytes from point reads and are distinct from the future
maintenance allowance, which also charges absent attempts, scan and decode work, and head checks
before issuing any work exceeding a slice limit.

### Format 16 Promise state and reaction graph

Use the plain Object Methods profile and its manifest.
The [Promise point codec](../nodes/promise-codec.md) specifies the `promise/` selectors
and encodings. The VM adds the constraints in `heap/promise.rs`, `vm/promises.rs` and
the continuation codec. All points in the table are in Execution. Every integer field is
an unsigned eight-byte big-endian word unless described as a tag or flags byte.
Reference identities and the owner IDs in keys are nonzero. Compartment IDs, reaction
indices and pending counts can be zero. The identity domains remain distinct even when
numeric contents coincide.

| Point family | Wire layout and role |
| --- | --- |
| Promise state | Key `promise/`, selector `01`, Promise object ID. Body tag `00` and count, `01` and fulfillment Value ID, or `02` and rejection Value ID. The Promise owns its required state and ordinary object companions. A settled state selects its Value cell. A pending count must be at most 1,024 and gives the exclusive upper bound of the ordered reaction range. |
| Pending reaction | Key `promise/`, selector `03`, Promise object ID and index. Decode fulfillment then rejection, each a compartment ID followed by action. Action `00` (`Then`) carries option tag `00` or `01`, the latter followed by a handler Callable ID, then a capability ID in either case. Action `01` (`Resume`) carries a continuation ID. Each branch selects its compartment and action targets in the roles below. |
| Promise Value cell | Key `script-promise-value/` and Value ID. The body is one complete profile Value encoding of at most 131,073 bytes. A selected cell follows its Value's ordinary object, native, Symbol or endowment edges. For a Callable reference, the same cell must contain an object of Function kind or a native value callable under this profile. |
| Result capability | Key `script-promise-capability/` and capability ID. The intrinsic body is exactly 24 bytes, target Promise object ID followed by resolve and reject function IDs. The generic body is exactly 25 bytes, tag `01` followed by result, resolve and reject Value IDs. The result selects an object or native Value and the two resolver cells use the Callable role. |
| Resolver slots | Key `script-resolver/` and function object ID. The 25-byte body is the target Promise ID, gate ID, flags byte and home compartment. Flags bit 0 distinguishes resolve (`0`) and reject (`1`). Bits 1 and 2 record deleted name and length metadata. All other flags are invalid. The function owns the slots, which select the Promise, gate and home. |
| Resolver gate | Key `promise/`, selector `02`, and gate ID. The body is exactly `00` (open) or `01` (used). A selected gate carries no outgoing edge. |
| Promise FIFO metadata | Execution key `promise/`, selector `05`, with no suffix, from `job_queue_key`. The `decode_job_queue` body is exactly 16 bytes: the FIFO head then the pending count. A committed queue has count zero and retains its head as independent scheduler state with no outgoing edges. The head can be any u64 because popping a job advances it with wrapping arithmetic. |
| Runnable job | Execution key `promise/`, selector `04`, followed by one u64 index, from `job_key`. The runtime writes a body with `encode_job` for dispatch during a private delivery. At a committed quiescent head every such key is invalid, regardless of index or whether the job body decodes. |

Check the state-to-object relationship in both directions. A state needs a Promise-kind
owner and a Promise object needs a state. Check each present reaction against its owner
and state. Only indices in the owner's pending range have ownership edges. A committed
settled Promise has consumed its reactions, so a reaction under settled state or beyond
the pending bound is unresolved and contributes no outgoing reachability. Detect gaps by
counting distinct present in-range indices and comparing with the pending count. Inspect
the supplied points without enumerating an implied range. An incomplete range still
permits positive paths through the independently present in-range reactions.

One call to `then` creates a single result capability and records it in both branches.
A mixed `Then`/`Resume` pair or two `Then` branches with different result IDs is
unresolved. Neither establishes a result capability or continuation link through that pair.
The independently typed handlers and valid compartment references still contribute edges.
For each `Then` branch, a missing handler has no Callable edge. A present handler
selects a typed Value cell, and the capability is required in both cases. Preserve
each independently validated target when another reference is absent or mismatched.
Branch compartments use the ordinary realm registration graph. Full callable-home
agreement for dispatch remains a separate check. Generic capabilities
apply the corresponding Value role to each cell independently. An intrinsic capability
selects a matching Promise-kind target independently of its two resolver links. Both
resolver links require distinct functions with matching target Promise, gate and home
in their slots, and with resolve and reject polarity in that order. The shared gate
and home must each resolve to their required companion. A resolver record
requires a Function-kind owner and excludes a Script closure on that owner. Independently
owned resolver slots retain each valid Promise, gate and home link even when another
link fails. Used gates and settled target Promises remain valid for ordinary resolver and
capability links. An active async frame selects its result capability only when the
intrinsic resolver pair shares the frame's home, its gate is open and its target Promise
is pending. Other dispatcher checks remain part of full continuation validation.

`Resume` requires both branches to name the same continuation with the same compartment.
The active `script-async/` root and `script-async-frame/` header must identify that
continuation. The frame's home and its pending owner `(awaited Promise, index)` must
agree with the reaction. Check this association in both directions. An invalid association
does not erase the active root's independently established paths through its frame's other
fields. Apply the verified code and exact continuation inventory checks below.

Malformed recognized wire records report corruption. Missing companions, wrong kinds
and mismatched relationships are unresolved even without a root path. Promise Value
cells, capabilities, resolver functions and gates can persist after their last incoming
link has been consumed. Such records confer no independent authority. Apply the same
local decoding and relevant forward validation to historical records and allow them to
remain unreached. The allocation floor does not confer reachability on its issued IDs.
Reject a malformed FIFO key or body, a nonzero count and any leftover job in Execution.
An inventory supplied without FIFO metadata establishes no queue evidence. The provisioned
runtime independently requires the metadata, and this partial diagnostic does not enforce
checkpoint-wide presence.
The [Promise allocation floor](native-reclamation-promise-allocation.md) is retained
protocol state and bounds the represented scheduler-issued identities.
[Promise Script associations](#format-16-promise-script-associations) have their own
content and authority checks.
Combinators, async iterator bridges and async generator continuations belong to later
profiles. This diagnostic supplies positive reachability evidence only.

| Reopened format 16 probe | Expected observation |
| --- | --- |
| Fulfilled and rejected Promises with distinct object-valued outcomes, plus an otherwise unrooted Promise with a valid outcome. | Reached state and Value cells distinguish the two live paths. The unrooted state and outcome have no independent root. |
| A pending Promise with multiple ordered reactions, distinct handlers in both branches, and intrinsic and generic capability results. | Every present in-range index has a positive path. Both branches retain their typed handler and capability targets. A standalone historical cell or capability remains unreached unless independently selected. |
| An active async frame with an admitted pending owner, then an independent change to the recorded index, action or home. | The original relationship reaches the reaction and frame. The inconsistent association is unresolved and other admitted frame edges remain traversable. |
| Missing state or settled cell, sparse or excessive pending count, stale reaction, wrong-kind handler or capability result, and incompatible resolver polarity or gate. | Missing and mismatched references stay unresolved, with surviving independent edges. Excessive count and malformed local encodings report corruption. A gap never drives point enumeration. |
| Run queued reactions and reopen the committed checkpoint. Vary the queue head, count, key suffix and record width, and inject a well-formed orphan job. | The advanced FIFO head is reached without guest edges. Zero and the maximum head are also accepted for an empty queue. Malformed records, a nonzero count and any runnable job are corrupt at the committed boundary. |

### Format 16 Promise Script associations

The Execution key `script-job-script/` adds one nonzero eight-byte big-endian `ScriptId`.
The body is exactly 40 bytes: a 32-byte Code content address and an eight-byte big-endian
home compartment, which may be zero.
The association selects the verified format 16 artifact and its registered ordinary home.
Check the current admission for the artifact's source digest in that home with the existing
host and guest grant rules.
Missing or inconsistent dependencies make the association unresolved, while malformed
keys, shapes or artifact encodings report corruption through their respective decoders.
Live Code and realm claims from independent paths remain valid.

An admitted evaluation writes this association on first queuing a Promise job for its
active Script.
The job codec carries the optional `ScriptId` and dispatch reads the associated artifact
and home.
The diagnostic's current grant check measures authority evidence.
Plain format 16 dispatch loads the verified artifact and home from the association.
Pending reactions carry typed handlers, capabilities or continuation IDs.
The suspended async header carries the artifact digest and frame home directly.
Neither points to the association.
A committed format 16 queue has no runnable jobs, so a historical association has no
incoming link from the committed graph and confers no independent authority.
Its ID still belongs to the [scheduler issuance floor](native-reclamation-promise-allocation.md).

Reopen after running a queued reaction from an admitted Script.
The association remains present and unreached while the admission independently reaches
its Code.
Vary the ID encoding, body width, Code target, home and current grant, and check that
only valid associations resolve.
For an admitted guest compartment, moving its exact Code grant to the numeric namespace
leaves the historical association unresolved.

### Format 16 ordinary async frame graph

Use the plain Object Methods profile and the continuation writer and decoders in
`heap/continuation.rs`.
The active Root marker, Execution header, awaited Promise, pending reaction and result
capability use the bidirectional checks above.
A quiescent checkpoint admits the pending-reaction owner and no runnable-job owner.
A header or slot without its required owner is unresolved even when it is unreached.
Each async invocation allocates its own result capability, reply Promise and resolver gate.
If more than one frame claims any of these identities, mark each competing frame unresolved
and withhold its reply edge while following its independently supported paths.
Distinct capability records can still conflict by pointing to the same reply Promise
or using resolvers with the same gate.
The marker is the single byte `01`.
The marker and header keys end with the same nonzero eight-byte continuation ID.
The header body records the 32-byte digest, four-byte function and Await offset, eight-byte
callee, home, global, result and awaited identities, the one-byte owner tag and eight-byte
owner index, and the ordered four-byte table dimensions.
Pending owner tag `00` identifies a reaction index.
Decode the format 16 header widths and omitted trailing zero dimensions using
`decode_async_header`.

Resolve the header's artifact digest to a present Code point and verify content addressing,
the Object Methods profile and the artifact's program structure using the existing verifier.
Use the one-based effective function coordinate in that program and require an async,
non-generator function at that coordinate.
Use the header's exact function-relative byte offset to select a verifier-reachable Await in that function.
An offset in the middle of an instruction, an offset for another operation, and an Await
without a reachable verifier state fail this check.
Async iterator step and close sites, generators and class continuations enter later profiles.
The artifact's digest, function coordinate and byte offset select code without introducing
separate function or instruction points.
Verify each present artifact once per diagnostic and reuse its verified program for the frames
that refer to it.
Materialize an Await verifier site once per artifact, function and byte offset
and reuse it for frame selection and restore checks.

The callee needs a Function-kind header and a Script closure for the same digest, effective
function, compartment and global.
Validate the artifact grant for the frame home using the closure grant rules.
Resolve the compartment registration and require the same ordinary global object and its
required identity marker.
Check method identity and home under the callable graph for functions that use a method home.
The closure determines the captured scope prefix, followed by the occupied parameter scope
and then the ordered scope entries at the site.
Captured positions must match the closure's scope identities.
Occupied scopes are distinct ordinary objects.
The site determines occupied versus empty lexical scopes and the catch binding's scope.
For an arrow the VM compares the frame receiver to the closure's separately saved receiver.
If these differ, keep the receiver slot unresolved and omit the edge to its substituted value.
The VM also validates required parameter, body, lexical and catch cells and their applicable
initialization and mutability rules.

The verified site supplies the operand and saved completion counts, active protected regions,
loops, pattern iterators, binding references, spread builders and object literal builders.
The header counts must agree with those layouts, including the number of active Finally
regions and the separate for-of and for-in counts.
Check each present operand against its applicable verifier-supplied representation constraints.
Catch and other protected-region metadata comes from verified code.
There is no additional handler point for those layouts.
For each of the following Execution families, the key starts with `script-async-` followed
by the listed suffix, a nonzero eight-byte continuation ID and a four-byte slot index.
Integer fields in these slot keys and bodies use big-endian encoding.

| Suffix | Ordered role and owned edges |
| --- | --- |
| `scope/` | Each scope position has an explicit empty encoding or an occupied encoding with an ordinary scope object ID. |
| `value/` | Index 0 is the required receiver, index 1 is the optional current statement completion, indices starting at 2 carry the required operands, and the saved completions immediately follow the operands. An optional value is byte `00` for absence or `01` followed by a complete Value. Follow each present profile Value. Empty scopes and absent completions still need their points. |
| `pending/` | One per active Finally region in restoration order. Decode the region, kind, target and optional Value with the continuation decoder. Return and Throw require a value. Normal, Return and Throw use the no-target marker. Break and Continue carry the target coordinate. Test the full ordered region, kind and target signature against the site's allowed pending relations. Follow each present Value. |
| `for-of/` | One per active for-of layout. Check its acquisition byte offset and synchronous mode. Follow the iterator object or native reference and the separately saved next Value. The saved loop accumulator at the layout's completion depth must be present. |
| `for-in/` | One per active for-in layout. Check its acquisition byte offset and distinct enumeration identity. Select the cursor with the same acquisition offset and suspended owner pair of continuation ID and slot index. The loop also needs its saved accumulator. |
| `binding-iterator/` | Check the acquisition byte offset and the site's permitted open or done state. An open record follows the iterator object or native reference and the saved next Value. A done record retains no such values. |
| `binding-reference/` | Check the resolve byte offset and permitted scope, global or unresolvable base. A scope base selects the named object and a global base uses the frame's global. The VM validates the selected binding against the verified resolve instruction and applicable scope cells. |
| `spread/` | Check the begin byte offset and distinct builder ID. Select the builder with the matching verified kind, begin offset and suspended owner pair. Its applicable callee, receiver and dense entry points carry profile Values. |
| `object-literal/` | Check the begin byte offset, operand position and distinct target. The same target must occupy the verified operand position, be an extensible ordinary object and have the matching target-keyed `script-object-literal-owner/` companion. The reverse companion validates ownership and confers no independent root. |

For-in cursor ownership uses the `script-for-in-cursor/` point and its
`script-for-in-snapshot/`, `script-for-in-visit/` and `script-for-in-seen/` companions.
All four keys carry the nonzero eight-byte enumeration identity after the prefix.
The cursor key ends there.
A snapshot key appends a four-byte prototype level and a four-byte index.
A visit key appends a four-byte index.
A seen key appends the complete name encoding and stores the four-byte visit index.
The cursor stores the acquisition offset, owner tag and owner pair, level and list counters,
and the current object as a complete profile Value.
Follow that object Value.
Require exact snapshot coverage at the selected level, exact visited indices and an agreeing
reverse membership point for each visited name.
Check name encoding, uniqueness, byte totals, cursor dimensions and aggregate activation
name bytes under the existing limits.
Names in these three tables are scalar property names.
The enumeration allocation floor is bookkeeping independent of cursor reachability.
Spread companion ownership uses `script-spread-builder/`, `script-spread-callee/`,
`script-spread-receiver/` and `script-spread-entry/`.
A call requires callee and receiver, a construct requires callee, and an array requires
neither singleton.
Entries are dense by record index even when an array builder has holes in its logical position.
Check the required singletons, exact ordered entry coverage and recorded byte totals, and
the aggregate activation limits for the selected builders.
Each cursor and builder identity must be at or below its respective allocation floor.
The spread allocation floor is the Allocation point `script-spread`.

Test exact coverage by indexing supplied points by owner, family and index.
Reject extra and orphaned points from an ownership relationship, and report a missing slot
by comparing the distinct in-range count against the verified dimension.
Use the same present-point method for cursor names and builder entries.
Claimed counts and byte totals must never cause allocation, probes or iteration over
absent indices.
The diagnostic may process present artifact bytes and verified metadata and examine
supplied points and their references.
It acquires no extra points, runs no guest code and changes no checkpoint state.

Malformed recognized encodings report corruption.
Missing or mismatched owners, ranges, code coordinates, layouts or targets leave the
associated records unresolved.
An unresolved frame retains its independently supported positive paths, including valid
ordinary header references and present slots whose ownership and encoding can be checked.
A locally valid value reaches its typed target through a valid ownership edge even when
another slot or relationship is unresolved.
An endowed output function in a frame slot, spread builder or enumeration cursor requires
the matching identity, tag and a registered home compartment with its ordinary global.
If that check fails, the structurally owned record remains visible and unresolved.
Its value supplies no edge to the function.
An out-of-range slot or stale reverse marker supplies no ownership edge.

Use the verified Await site and reuse the VM's `restore_activation` checks for the frame layout,
value roles, lexical cells and ordered protected-state constraints.
Run them against a read-only view of the supplied points only after verifying the site's
dimensions and preflighting exact companion coverage.
Inspect surplus and ownerless input points separately because restoration reads its expected
records.
The result certifies these restoration checks and graph associations.
Executing the resumed code and consuming a runnable job require the dispatcher and its
separate job protocol checks.

| Reopened format 16 probe | Expected observation |
| --- | --- |
| Suspend at a reachable Await with nested protected regions and active loops, with distinct otherwise unrooted references in receiver, operands, pending completion, loop iterator and next value, and for-in cursor. | Each valid route has a positive path. Captured scopes, pending signatures, loop acquisition offsets and cursor ownership agree with the verified site. |
| Independently change the artifact, function or Await offset, the closure or realm association, or an encoded pending kind or target. | Code, layout and ownership failures are unresolved. Malformed wire data reports corruption. Independent valid paths remain visible. |
| Omit a required point, add an out-of-range slot or ownerless companion, or change one owner, role, index or byte total without changing the recorded size. | Exact coverage reports the inconsistency even with no root path. No claimed count causes probes for absent indices. |

### Format 16 binary backing graph

The local classifier uses the Heap page key from `heap/bytes.rs` and the header codec from
`heap.rs`. The traversal checks each decoded point against the selected inventory.

| Point | Local role and inventory checks |
| --- | --- |
| Uint8Array header | The view owns its header and selects its shared backing identity. The codec rejects an overflowing offset plus length. Resolve the edge only to an ArrayBuffer whose byte length is at least the view end, allowing a zero-length view at the end. Report a missing or wrong-kind target or an out-of-range view as unresolved. |
| ArrayBuffer header | The header records the buffer's byte length. A live buffer keeps all its present, in-range pages regardless of which views reach it or which spans they cover. A buffer reached directly from a root has the same ownership. |
| Heap binary page | The key is tag 5, a nonzero eight-byte big-endian object ID and a four-byte big-endian page number. The value is exactly 4,096 bytes, including for a partial last page. The page is owned by the named buffer and carries no outgoing identity edge. Report an absent or wrong-kind owner or a page starting at or beyond the buffer length as unresolved, even if the page has no root path. Check the page bound without wraparound. |

Absent pages represent zero-filled spans. Traverse present page points in the supplied
inventory, checking one page and its owner at a time, with no walk over implied zero pages
or expansion by buffer length or view length.
The page reader checks length and accepts all-zero bodies and nonzero bytes beyond the
logical end of a partial page. Normal writes elide zero pages and initialize padding to
zero. Neither writer convention is an extra classifier validity check.
Native transfer's profile validators do not generally validate binary page ownership or
view ranges, so successful transfer does not substitute for these graph checks.

Use a format 16 checkpoint with two live aliases of one buffer, a nonzero witness on its
partial last page, and a present page outside both view spans.
Also root a separate buffer directly, with a present page and a sparse hole.
Check the exact reached backing identities and page keys, and compare with an otherwise
identical unrooted buffer whose valid page is unreached.
Use independent variants for an orphan page, an owner of the wrong kind, an out-of-range
page or view, and malformed page key and body widths.
Confirm that these yield corruption or unresolved diagnostics as appropriate without
turning a page into a root, and that a missing sparse page yields neither diagnostic.

### Format 16 indexed Map and Map Iterator graph

Use the plain Object Methods format 16 profile and its manifest.
Its collection representation comes from `heap/indexed_map.rs`, `heap/map_iterator.rs`,
`heap/value.rs` and the generated Map order index.
All points below are in Heap, object IDs are nonzero eight-byte values, and integers in
keys and bodies use big-endian encoding.
Here `first` is both the current generation and its inclusive lower ordinal bound, and
`next` is the exclusive allocation frontier.

| Point family | Wire layout and role |
| --- | --- |
| Map header | Key tag 1 and owner ID, body tag 2 and exactly three u64 fields in order `size, next, first`. Require `first <= next` and `size <= next - first`. The Map owns its header and active generation records. |
| Indexed entry | Key tag 3, owner ID, generation u64 and one canonical Map key encoding. Body ordinal u64 and one Value encoding. The active pair supplies strong edges to both decoded values, including the identity in the point key. |
| Order point | Key tag 4, owner ID, generation u64 and ordinal u64. The body is exactly the canonical key bytes in the matching entry's key. It is a companion of the same active pair. |
| Order mask | Key tag `0x12`, owner ID, generation u64, one depth byte and prefix u64. Body is one nonzero u16 mask. Depth is 0 through 15 and the prefix fits exactly the depth's leading nibbles, with zero prefix at depth zero. A set bit at depth below 15 selects the child with that nibble appended. At depth 15 a set bit selects the ordinal obtained by appending that nibble to the prefix. Masks are index companions with no guest identity fields. |
| Map Iterator header and cursor | Header key tag 1 and iterator ID, body tag 11 and one kind byte (0 keys, 1 values, 2 entries). Cursor key tag `0x13` and iterator ID, body exactly `[0]` when completed or tag 1, `next` u64 and source Map ID when active. The iterator owns its cursor. An active cursor selects its Map, with no edge to any last-yielded key or value. |

Decode the complete key and value fields using `decode_value_for_profile`.
Each field is at most `MAX_VALUE_BYTES` (131,073 bytes).
The key must also round-trip byte-for-byte through `encode_map_key`, which canonicalizes
signed zero to positive zero and projects native aliases to their canonical key encoding.
The number codec accepts the canonical NaN representation, and the string codec accepts
every sequence of UTF-16 code units with valid byte framing.
Only the key requires Map canonicalization.
A present undefined value counts as an entry.
Object references, endowments with their identity and tag, admitted native intrinsic
identities and well-known Symbols follow the same target rules as in ordinary value slots.
Scalar null, undefined, Booleans, Numbers and Strings supply no target.
Guest Symbols and BigInt require later profiles.
Legacy Map uses the shorter metadata body and unversioned entry and order keys.
The plain format 16 inventory uses the indexed layout exclusively and does not qualify any
legacy layout, Set or Set Iterator layout, later collection tuple or consumer-invoke tuple.

Index the supplied points by typed owner, generation and their encoded key, ordinal, or
mask coordinate as applicable.
Every entry, order and mask point requires a matching Indexed Map header.
Generation equal to `first` is active, and a later generation is inconsistent.
For the active generation, require all entry and order ordinals to be in `[first, next)`.
Join both directions of each pair by exact canonical bytes and ordinal.
Each active pair must have a complete marked path from the root mask through its leaf bit.
Check each present active non-root mask against its parent bit and each set child bit against
its child mask. Require each marked leaf ordinal to have exactly one active pair and each
active ordinal to be represented once. The number of active pairs and marked leaf ordinals
must agree with the header size. Require the root mask exactly when size is nonzero.
An inconsistent pair or path supplies no established membership edge.
An independent consistent pair can still supply positive paths, while an inconsistent
inventory remains insufficient for removal.

Deletion removes the matching entry and order record and clears its leaf bit, removing empty
masks as needed. It leaves `next` unchanged.
Replacing a value keeps the ordinal. Reinsertion appends at `next`.
A nonempty clear sets size to zero and `first` to `next`, retiring the old generation
with its old points still present. An empty clear leaves the header unchanged.
An older entry or order point has its ordinal in `[generation, first)`.
Apply wire decoding and owner checks to older records without requiring their historical
pairs, complete mask paths or guest targets for active graph resolution.
They contribute no active guest edges and are not required active companions.
Preserve the current header, active pairs and active masks of a reachable Map exactly.
Keep these roles distinct from the historical points and apply the tuple's transfer
requirements before any future removal of those points.

An iterator requires exactly one cursor with the same owner, and a cursor requires a
Map Iterator header. An active source must have an Indexed Map header, with cursor
`next` no greater than the source's `next`. Equality is allowed before exhaustion,
and an earlier cursor below `first` survives clear and can observe later insertions.
The selected Map is live regardless of iterator kind, before and after a yield, and
even when it currently has no members. A completed cursor keeps its one-byte marker
and confers no Map edge.
Following a Map that is its own key or value, or following a cycle between Maps and other
owners, closes over already selected identities.
An object referenced only by a validated active key has the same retention as one
referenced only by a validated active value.

Report malformed encodings as corruption and missing owners, targets, cursors, paired
records or contradictory active markers as corruption or unresolved inventory
diagnostics, including when the defective point has no root path.
Valid sparse holes and structurally valid retired points with absent guest targets need
neither diagnostic. Transfer validation alone does not establish this classifier's coverage.
Decode present inventory points and check the constant-width mask fanout and the fixed
16-level path. Do not expand `size`, `first`, `next`, cursor positions, or gaps into
inventories of inferred rows. The diagnostic remains read-only.

| Reopened format 16 probe | Expected observation |
| --- | --- |
| Commit a rooted Map with sole-path object key and value witnesses, a present undefined value, and a self-reference. Add a separate unrooted Map cycle with otherwise valid companion points. | The rooted header and exact active entries, order points, and masks are reached with both object witnesses. Self-reference terminates normally. The unrooted cycle has no root path. |
| Persist a mixed key set containing signed zero, NaN, a String with unpaired surrogate code units, a well-known Symbol, a native intrinsic and an endowment. Include signed zero as an entry value. | The canonical key bytes identify the same entries after reopen. The Symbol, intrinsic and endowment resolve under the same identity rules as ordinary value slots. The value preserves its signed zero. |
| Root an unfinished iterator as the only path to its Map, then advance, delete a pending entry, replace another value and reinsert a key before commit. Reopen without stepping the iterator before taking the inventory. | The cursor and source are reached. The deleted witnesses and replaced value have no edge from the old ordinal. On stepping after reopen, replacement keeps its place and reinsertion comes last. |
| Keep an unfinished iterator across clear and insertion and a completed iterator whose source has no other root. Use distinct object keys and values in the retired and new generations. | The unfinished iterator and the fresh entry's companions are reached. The historical entry and order records and their targets have no path through the cursor. The completed cursor is reached without its former Map. A later insertion is visible only to the unfinished iterator. |
| Vary the coherent inventories with an invalid key width, noncanonical key, truncated value, future generation, orphan owner, absent or mismatched pair, duplicate ordinal, missing child mask, zero mask, extra leaf or incorrect header count. Vary iterator state independently with a missing or malformed cursor, wrong owner kind, absent or wrong-kind source, or cursor beyond `next`. | Diagnostics expose the inconsistent points or required missing records. An unproven pair or cursor does not create a positive path. Valid retired records, deleted gaps and an absent root mask on an empty Map need no diagnostic. |
| Supply equivalent sparse inventories with very different ordinal frontiers and cursor positions, including near the u64 limit. Increase a header count beyond the present pairs while keeping it within the representable interval. | Traversal work is governed by present point bytes and fixed-depth marker checks. Large frontiers do not cause expansion, and an overstated count reports disagreement without probing the implied ordinals. |

### Format 16 Array Iterator, String Iterator and StringData graph

Use the plain Object Methods format 16 profile and its manifest.
The record authorities are `heap/array_iterator.rs`, `heap/string_iterator.rs`,
`heap/string_object.rs` and the object and Value codecs.
These are Heap points. IDs are nonzero eight-byte object IDs and all multi-byte integers
and UTF-16 units use big-endian encoding.
Header keys are exactly tag `0x01` and the owner ID.

| Point family | Wire layout and graph role |
| --- | --- |
| Array Iterator header and cursor | Header body is exactly `[0x0a, kind]`, with kind 0 for keys, 1 for values, and 2 for entries. The cursor key is `0x11` followed by the iterator ID. The body is exactly `[0]` on completion or tag 1, a u64 next index, and one object-valued reference field when active. The iterator owns the cursor, and the active cursor selects its receiver. |
| String Iterator header and cursor | Header body is exactly `[0x0c]`. The cursor key is `0x14` followed by the iterator ID. The body is exactly `[0]` on completion or tag 1, u32 source length and u32 next offset, both in UTF-16 units. The iterator owns the cursor and the required suffix of the captured source. |
| String Iterator source chunk | Key tag `0x15`, iterator ID and zero-based u32 chunk index. The body is a nonempty even-length sequence of at most 512 raw UTF-16 bytes. Required indices and exact sizes follow the owner cursor. |
| String wrapper header and StringData chunk | Header body is exactly tag `0x09` and a u32 UTF-16 length. A chunk key is tag `0x10`, wrapper ID and zero-based u32 chunk index. It has the same UTF-16 framing as a source chunk and follows the wrapper header length. The wrapper owns all its StringData chunks, including data for virtual indexed properties. |

An active Array Iterator cursor is at most 139 bytes, using a Value field of at most
130 bytes under `MAX_REFERENCE_BYTES`. Its index is at most `2**53 - 1`.
Decode the whole receiver field under the selected profile.
The admissible Value variants are `Object` and `Native` only.
Resolve a heap object by its ID without imposing an Array brand on it.
Resolve a native value through its admitted intrinsic identity, or through its identity
and tag for a `ByteOut` endowment.
The format 16 generic method can capture ordinary array-like objects, callable objects,
primitive boxes, an Array or a Uint8Array view.
The String primitive can reach StringData through the String wrapper allocated by the
factory. A well-known Symbol, Number or Boolean can use the ordinary wrapper produced by
the format 16 factory. Primitive encodings are invalid in the receiver slot itself.
Current receiver length and property existence place no additional bound on the cursor.
Guest next obtains length when stepping, and a receiver may have shrunk since publication.
Inventory traversal performs no getter calls and does not probe indices up to the cursor.
Typed-array iterator factories and Set layouts require their own admitting profiles.

A String Iterator active cursor satisfies `offset <= length <= 65536`.
Its captured bytes carry no reference to the value or object originally converted by the
factory. The cursor carries no edge to the last yielded result.
A String wrapper also has length at most 65,536 units.
For either kind of UTF-16 chunk, the exclusive end index is `ceil(length / 256)`.
For an in-range index `i` the body has exactly `2 * min(256, length - 256*i)` bytes.
Use the range check before doing offset arithmetic.
An empty String wrapper has no chunks and any nonempty wrapper requires the whole range
from zero to the exclusive end.
Where an active String Iterator has `offset < length`, its required range starts at
`max(0, offset - 1) / 256` rounded down and ends at the same exclusive bound.
The preceding code unit may be in a different chunk. Require it where the range includes it
and reject a cursor offset between a leading surrogate and its trailing surrogate.
All isolated surrogate units remain legal, including in StringData and at a cursor boundary.
The last yield stores `offset == length` and deletes the final retained chunks in the same
update. The next attempt stores the completed marker.
Both the active-at-end state and the completed state require zero chunks.
The writer deletes retired prefix chunks during advancement, so a present prefix chunk
or any chunk at the end or after completion is inconsistent.
Neither chunk family carries a guest edge or supplies a root.

Each Array Iterator and String Iterator header requires exactly its own cursor, and every
cursor and chunk requires the corresponding branded owner.
For String Iterator chunks that also requires a valid owner cursor.
Classify malformed wire records as corruption and check companion presence, owner kind,
receiver targets and source or backing ranges even for otherwise unrooted owners.
Index each distinct supplied chunk by owner and index. Validate the interval and width of
each present chunk, then compare the distinct valid count to the required interval width.
This proves coverage without enumerating a missing interval or allocating from the length,
offset or cursor index. Check the String Iterator surrogate boundary by looking up at most
the two indexed chunks that contain its adjacent code units.
Incomplete coverage or an invalid relationship prevents an inventory-wide removal proof.
Keep ordinary properties and prototype companions on selected identities under the
ordinary object rules. Independent references to an iterator's former receiver or a
yielded object retain those targets through their own paths.

| Reopened format 16 probe | Expected observation |
| --- | --- |
| Root a partially advanced Array Iterator as the only path to an ordinary getter-backed receiver and its own or inherited object-valued properties. Root a completed iterator with an otherwise unrooted former receiver. Repeat with a String wrapper or borrowed generic iteration over a Uint8Array view. | The active iterator reaches its cursor and receiver, with the receiver's independent property, StringData or backing edges. Inventory runs no getter. The completed marker is reached without a former receiver edge. |
| Borrow Array iteration on an admitted native intrinsic and an authorized endowment. Commit a receiver whose length shrinks below its cursor, and test a well-formed cursor with the maximum index. | Native receivers follow their respective intrinsic and endowment roles. The large or now out-of-range index is valid persisted state and causes no index enumeration. |
| Capture a converted source whose surrogate pair straddles chunks, advance to the pair, and reopen with only the iterator rooted. Repeat after yielding the pair, after the final yield, and after observing completion. Also retain a separate wrapper with identical UTF-16 units. | The pre-yield chunk range permits the original two-unit yield. The post-yield iterator reaches only its required suffix. At end and on completion it reaches no source chunks. The converted receiver has no edge from the iterator, and the separately rooted wrapper retains its own complete range. |
| Corrupt an Array cursor kind, width, tag, index, receiver Value or target. Corrupt a String Iterator offset, omit its boundary lookbehind chunk or place its cursor inside a pair. Vary chunk owner, family, range, body width and presence independently for both String representations. Include extra retired and completed source chunks. | Invalid encodings and cross-point inconsistencies are diagnosed even with no root path. Valid empty strings and isolated surrogates are accepted. Missing ranges and a large Array cursor do not drive point enumeration. |

The native diagnostic already follows the format 16 object and execution families above
when it can inspect a complete inventory.
Production reclamation still requires the following work.

1. Stage typed record facts against one exact head in bounded transactions.
   [Native projection ingestion](native-inventory-projection.md) stages the covered
   plain format 16 families and records uncovered families as blockers.
   The [inventory bookmarks](native-inventory-bookmarks.md) preserve exclusive
   scan positions, including range boundaries.
   Commit each position together with the facts and unresolved obligations derived so far.
   Track coverage independently of the position.
   A positional bookmark alone supplies no evidence about earlier records.
2. Verify cross-record relationships in bounded steps before sealing the strong-reference
   projection for the [mark workspace](native-strong-mark-workspace.md).
   [Native header verification](native-projection-verification.md) checks the original
   source and its typed object references, one source point per call.
   The private workspace preserves each role's result, including missing or incompatible
   headers, and the remaining coverage gaps across restart.
   For example, a [single async frame slot](native-reclamation-frame-slot-candidates.md)
   supplies its owner, index and optional reference.
   Validating the owner, its Code, the frame layout, and attachment to a suspended reaction
   still requires other records.
   Apply the corresponding owner, home, grant and issuance checks to Promise records.
3. Extend the plain tuple inventory using each successor profile's encoder and decoder guards.
   Include guest Symbols, Set order and active membership, saved generators, template sites, and
   class and async iterator records.
   Treat packed Set masks and spills as an adapter representation with their own metering.
4. Extend resolver-capable tuples with `vm/consumer_pins.rs` and the generated pin codec.
   Classify the lineage enrollment and issued serial floor as retained protocol state.
   The live pin selects distinct origin and home bindings, resolver identity, target Promise,
   gate and validation associations. Check agreement with the enrollment and role records.
   Exercise retirement with other live authority and confirm that the serial floor and lineage
   survive without treating a retired token or consumer bytes as roots.
5. Cross-check the complete tuple inventories with native transfer validation and independent
   checkpoint inventories before qualifying bounded scan or planning.

## Bounded native SQLite point inventory

The native adapter exposes an explicit read-only step for the plain format 16 checkpoint.
The step takes the expected committed head, optional opaque continuation, and separate
record-operation and logical-byte allowances.
It returns one raw point with its exclusive continuation, a continuation at an inventory
range boundary, a deferral that leaves the input continuation reusable, or inventory exhaustion.
Exhaustion certifies traversal of the supported authoritative point tables at that head.
Role classification, cross-record checks, liveness, and removal are separate work.
There is no inventory work during ordinary open, wake, delivery, publication or close.

The private cursor belongs to the database path and revision.
Resumption assumes the path still names the same lineage and revisions are unique within it.
The cursor keeps its table and namespace range and last consumed BLOB key, or the start of
the next range.
The traversal visits the record table and then the collection table when present, each
in its primary-key order.
The record table has a range for each namespace and the collection table has a Heap range.
Schema routing makes the point sets disjoint.
Within a range the step uses its namespace and, after the first point,
`WHERE space = ? AND key > ? ORDER BY key LIMIT 1`.
The strict two-column primary-key seek avoids a row-value comparison that can re-read a
candidate's key in the SQLite virtual machine.
An empty seek ends its range. There is no OFFSET, sort or application-level index.
The cursor survives reopening with the same path and revision while the host retains it.
For process restart, the host may separately capture a
[durable inventory bookmark](native-inventory-bookmarks.md) under the source-token
and exact-head contract.

Each step that seeks verifies the exact expected head in the same SQLite read transaction.
An intervening publication stales the old head and its continuation.
A cursor with a different path or revision yields stale.
The adapter supports shared and split layouts and the packed-capable layout when a probe
finds the pack table empty in that snapshot.
Another logical format, including every consumer-message-delivery format, or a nonempty
pack is unsupported by this operation.
The opaque head consumer bytes are compared and charged as metadata.
Pin authority and output disposition have separate contracts.
The traversal does not certify pins, inspect output batches or transfer bookkeeping, or
observe a private writer's changes.

| Issued probe | Operations | Logical bytes |
| --- | --- | --- |
| Head length | 1 | 32 for four native length fields. |
| Head contents | 1 | Actual UTF-8 format, revision and frontier bytes and opaque consumer bytes. Preflight bounds TEXT conversion with twice the stored text lengths. |
| Packed table existence, when applicable | 1 | 1 for the Boolean result. |
| Successor within the range | 1 | 16 for key and value lengths, 1 for the namespace and the lower-bound key bytes when present. Add 1 and the returned key and value lengths when materializing a point. |

These are logical bytes at the inventory boundary. A reserved point is charged before
copying it into Rust. A failed head materialization conservatively charges its reservation.
Each executed statement, including an absence probe, is charged even if it defers or is
repeated by another step. The cursor's key is borrowed as the SQL lower bound and is
charged before binding. A point and its cursor share the returned key, and the cursor
takes ownership of the observed revision without copying the opaque head contents.
Zero allowance in either dimension issues no probe and charges zero.
Reserve fixed probe costs before each statement.
SQLite storage lengths gate variable-size projection, so oversize head and point data
do not cross the result boundary.

A sufficient grant for the next quantum is four operations and 50 fixed bytes, twice
the stored head text lengths, the head consumer length, any bound-key bytes and the full
encoded successor (namespace, key and value), if any.
The largest encoded head and point for the selected store therefore give an allowance
independent of graph size. A finite stable inventory reaches exhaustion after one
advancing step per point and at most six range-ending steps.

The SQLite statement counters are separate from the allowance.
The native opcode probe verifies that continuations use both primary-key columns with
`SeekGT`, and the history and adapter fixtures check full-scan steps, sorts, automatic
indexes, and virtual-machine steps.
The seek uses a bounded number of search comparisons per index level and advances by at
most one successor within the range.
In a `WITHOUT ROWID` table SQLite may allocate and read an entire overflow cell for a
B-tree comparison, including bytes of values the step never projects. Native search
space and pager work therefore also depend on the largest encountered encoded index cell.
A short-grant probe cannot bound those costs by the reported logical bytes.
A physical budget that limits this internal overflow work remains an adapter qualification
gap for reclamation.

An instrumented fresh-process probe used the shared layout and three increasing one-byte
keys in one namespace. The middle row held the deferred value and the other values were
one byte. At each width the program compared an open plus the first point with an open,
the same first point and a deferred continuation (four operations and 256 bytes granted).
Both continuations charged 3 operations and 55 logical bytes and observed 63 VM steps,
zero full-scan steps, zero sorts and zero automatic-index rows. Subtracting the matching
baseline in the repository's bundled SQLite page probe gives these acquisition counts.
Acquisitions include SQLite cache hits.

| Deferred value bytes | Additional ordinary page acquisitions | Additional overflow page acquisitions | Additional B-tree payload bytes requested |
| --- | --- | --- | --- |
| 512 | 2 | 0 | 0 |
| 131,072 | 2 | 64 | 262,158 |

### Read-only storage-order inventory experiment

A consumer that needs the next raw point independently of ordering may request
storage-order inventory on the private native rowid fixture for plain format 16.
The existing `inventory_next` retains its key order and cursor.
Use a distinct, opaque cursor type whose continuation cannot be used with the key-order API.
Bind it to the database path and committed revision, assuming the path continues to name the
same lineage and that revisions are unique within that lineage.
Verify the exact expected head in the same SQLite read transaction as the point probe.
A wrong path, revision or expected head stales the request and preserves the cursor.

The cursor stores only the last consumed signed rowid as its position.
Preserve this position across SQLite `VACUUM` and reopen at the same committed head.
The private fixture declares its integer storage identity as an `INTEGER PRIMARY KEY`.
See the [SQLite rowid table contract](https://www.sqlite.org/rowidtable.html).
The first point is the minimum rowid and a continuation uses a strict signed integer
rowid seek to the first greater rowid.
Support the entire signed range, including `i64::MIN` and `i64::MAX`, without a sentinel
rowid or arithmetic increment at the boundary.
Issue at most one such point probe per step, without namespace scans, a BLOB-key index
seek, or fetching the previous point's key.
An empty probe certifies exhaustion for this snapshot.
A sufficient grant advances one point or completes, so a finite stable inventory exhausts
after one step per point and one empty step.
The physical traversal order changes no frozen guest ordering, point identity or contents.

Charge each issued head and point probe, including deferral and absence.
Reserve fixed metadata costs before issuing the probe and account for the signed rowid
bound when bound, the candidate rowid, namespace and stored key and value lengths when
returned, and the full encoded point when admitted.
Compare storage lengths with the remaining byte grant before extracting any key or value.
Charge any key or payload extraction, including inside SQLite, against the reserved grant.
A short positive grant may defer without consuming the candidate or advancing the cursor.
A zero grant in either dimension issues no probe.
Document a sufficient grant using the largest indivisible head and point in the fixture.

Compare storage-order results with the key-order inventory from the same snapshot.
Use mixed namespaces and points inserted out of rowid order, with negative and positive
rowids and both signed endpoints.
Verify exact namespace, key and value bytes, no duplicates or omissions, strict resume,
and finite exhaustion. Exercise a short grant followed by a sufficient grant using the
same cursor, as well as a vacuumed and reopened fixture and stale requests.

The key-order control measured 393,237 bytes of B-tree payload requested while
deferring a successor with a 131,072-byte key.
For storage order, measure key width and value width independently at 512 and
131,072 bytes with fixed short outer points and a deferred middle point.
Subtract a matched fresh-process open-plus-first-point baseline for each width.
Once a wide-key point has been consumed, also subtract a matched baseline ending at
that point from a run that resumes to a short successor.
Report ordinary and overflow page acquisitions and requested B-tree payload bytes
together with logical charges and statement counters.
The measurements must show no overflow fetch for a deferred key or value, no overflow
fetch to recover the previously consumed wide key, and rowid search work bounded by
table depth independently of those widths.
When admitting wide bytes, show exact contents and a native fetch bound in terms of the
admitted bytes and table depth.
Large head metadata and production schema compatibility and integration remain
separate qualifications.

### Read-only locator qualification experiment

Use the three-point probe above as the control for exploring a locator that can preflight
a successor before fetching its value.
The experiment covers authoritative points in the plain format 16 shared layout.
A private native fixture may use another physical table layout or an optional index if it
can faithfully represent those same points and the same ordered range traversal.

- In fresh processes, use the same three increasing one-byte keys in the same namespace,
  with one-byte outer values and a middle value of either 512 or 131,072 bytes.
  For each width and each physical layout, subtract its own open-plus-first-point baseline
  from open, the same first point, and a deferred continuation using four operations and
  256 bytes.
  Use the bundled SQLite page probe to report ordinary and overflow page acquisitions and
  requested B-tree payload bytes, alongside logical charges and statement counters.
  To close this short-key deferral case, show that the continuation does not request the
  middle value's overflow payload at either width and that its native work is bounded
  independently of that deferred value's width.
- Compare the admitted successor with the current inventory using the same input cursor.
  Check the namespace, exact key and value bytes, and the charge for materializing the
  point, including any locator and record lookup attempts.
  Document a sufficient operation and byte allowance for the experiment and demonstrate
  that it advances at both widths.
  Verify that the exclusive lower bound skips the preceding point, that reusing the
  retained cursor after deferral returns the same successor, and that continuing with
  the resulting cursor reaches the third point without repeating the successor.
- Account for the locator's key and metadata reads, index depth, native allocations and
  overflow behavior.
  The short-key, large-value probe leaves large keys, large head metadata, and nonempty
  packs to their own bounds and qualification.

Before real adapter integration, demonstrate how the locator and authoritative records
remain in exact agreement within a coherent expected-head snapshot, including after
publication, rollback, and reopen.
Any foreground bookkeeping must satisfy the existing point wake and publication bounds
and must scale with affected records and bytes.
Ordinary opens and wakes must work without eager migration, background builds or
catch-up. Any persistent layout or metadata change needs explicit compatibility and
transfer evidence.
The experiment is read-only and supplies no removal authority.

### Native measurements on the plain format 16 fixture

Run the [bundled SQLite probe](../../tests/support/sqlite-page-probe.py) from the repository root.

```sh
CARGO_PROFILE_TEST_DEBUG=0 python3 rust/pigiron/tests/support/sqlite-page-probe.py --inventory
```

The [fixture](../../tests/sqlite_inventory_pages.rs) starts a fresh process for each
observation and subtracts the matching process that stopped immediately before the step.
The parent identifies overflow pages using SQLite's `dbstat` outside the measured process.
Acquisitions include cache hits. Requested payload bytes count SQLite B-tree payload calls.

| Traversal and deferred field | Ordinary page acquisitions | Overflow page acquisitions | Requested payload bytes |
| --- | ---: | ---: | ---: |
| Historical shared layout, 128 KiB value | 4 | 64 | 262,158 |
| Fixture in key order, 128 KiB value | 5 | 0 | 0 |
| Fixture in key order, 128 KiB key and 512-byte value | 5 | 96 | 393,237 |
| Fixture in storage order, 128 KiB value | 4 | 0 | 0 |
| Fixture in storage order, 128 KiB key | 4 | 0 | 0 |

In the private fixture the declared integer primary key locates table rows directly.
A separate unique index on `(space, key)` supplies key order.
The key-order seek compares indexed keys and then follows the rowid to the table.
A candidate reserves one extra operation and eight bytes for that latter lookup.
The small-head continuation charged four operations and 63 logical bytes when deferring.
The ordinary acquisition column counts the whole step, including two acquisitions
of the head table in each measurement.

Storage order takes a single table seek independent of namespace and key width.
SQLite descends the integer B-tree and reads the selected record header for the BLOB lengths.
Only an admitted point materializes its BLOB columns.
This ties seek work to tree depth and payload work to the sizes of the admitted columns.
The cursor carries the integer position along with its path and expected revision.
A sufficient allowance is three operations and 64 fixed bytes plus the conservative
head contents and the encoded point (one namespace byte, key and value).
The head length preflight uses twice the stored text lengths plus the opaque consumer length.

On the small-head fixture, storage-order deferral charged three operations, 61 logical
bytes and 74 SQLite VM steps for both widths of each independently varied field.
Admitting the 128 KiB value touched 32 overflow pages and requested 131,072 payload bytes.
Admitting the 128 KiB key and its one-byte value touched 33 and requested 131,073 bytes.
Retrying produced the same bytes and page counts as direct admission.
Reading the next short point after the wide key cost 72 logical bytes, four ordinary
acquisitions, zero overflow acquisitions and zero requested payload bytes.
All of these observations recorded zero full-scan steps, sorts or automatic index rows.

The [snapshot tests](../../tests/sqlite_inventory.rs) verify both traversals' point
sets, signed rowid endpoints, same-head cursor resumption after `VACUUM`, private
writer isolation, rollback and stale-head rejection.
The fixture reader is available with `native-sqlite,conformance-cli`.
Large heads, packed collections, foreground point operations and transfer on a
candidate production layout still require independent qualification.

## Native format-68 local reference diagnostics

The [reachability contract](../nodes/finalization-native-reachability.md) separates
local decoding from verification of the complete graph.
A diagnostic may report the possible root, owner, strong edge, weak endpoint and
conditional value facts of a single logical point.
Keep namespace tags on all references, including ByteOut authority and operation.
Distinguish a recognized record with no outgoing references from an unclassified
record, and reject malformed local encodings in recognized families.
Treat the grant as a root of its artifact and the registered compartment as a root of
its global and guest registration.
An unreferenced artifact, allocation floor, object header or property index supplies
no independent root.
Record references from the descriptor and its live symbol key rather than the
corresponding order or reverse index.
A live ByteOut operation requires its authority object and home compartment.
A closure retains its home, artifact, global and captured scopes in lexical order.
A view retains its backing buffer.
Only a live Proxy or active revoker contributes references through its internal slots.
Keep a registration's weak target and optional token distinct from its callback and
held-value paths, even when identities coincide.

A decoded relationship still requires matching owner, issuer and companion checks.
In particular, conditional WeakMap values require a corresponding membership and both
marked guards, held values require their registration, and strong collection entries
require active membership in the owner's current generation.
Do not turn a point classification, a successfully decoded prefix or an isolated
collection index into an absence claim.

### Format-68 diagnostic closure

For a known guest-written fixture, compare a repeated scan of the local relationships
with the indexed ephemeron marker over the same borrowed writer view.
Join weak owners, membership and payload records, registration frames, held values
and token markers before admitting their relationships to the marker.
Treat an encountered manifest intrinsic or well-known Symbol as independently live.
A settled Promise retains its stored result, and a pending Promise retains its
reactions, including any callable, result capability or suspended continuation.
An empty queue, historical script association, resolver gate or stored value alone
does not root a guest object.

Exercise an initially rooted WeakMap chain, a self-retaining cycle, a closure capture,
a registry-held path and cleared strong collections on both stores.
Drop the roots in a sealed edit and repeat after rollback.
Compare both registry and target membership after completion, including a deferred
attempt before the first marker step.
An unrecognized record or failed join must stop the diagnostic.
This fixture checks the marker on supplied relationships only.
It cannot justify clearing a target, publishing a callback or omitting a family from
the completeness proof.

For ordinary async suspensions, require agreement between the independent execution
root, frame header, exact pending reaction and owned slot coordinates.
Check every declared extent as well as the absence of surplus slots.
The result capability must be intrinsic to the frame home, with an open resolver
gate and a pending result Promise, even when the result has no other references.
Resolve the callee against the admitted compartment, exact Code grant, one-based
function handle and verified suspension site, including iterator-close selection.
A diagnostic may retain the predecessor cursor of an artifact and seek it again in
the same borrowed inventory.
Recheck the exact address, profile and content identity on that read.
This permits later verification without keeping every compiled program in memory.
A generator-owned resume has a separate owner obligation and receives no ordinary
async root merely because a reaction names it.

Include a single-function artifact suspended in its only body, and a pending function
whose awaited Promise and result would otherwise be unreachable.
Pair these with an unrooted reaction, a live handler capture, and a settled result.
Remove a held-value companion from each backend's private writer overlay, require
failure before membership is reported, and verify the original checkpoint after discard.

The local diagnostic preserves a suspended slot's family, continuation and zero-based
index even when its value has no identity edge.
Report required, present-optional and empty value encodings distinctly.
Keep the iterator-close selector and the literal reverse owner as validation facts.
Neither a selector nor a reverse owner creates another strong edge.

### Promise captures and internal handlers in format 68

Apply the [execution inventory's Promise relationships](native-reclamation-execution-61.md)
to the corresponding format-68 records, using the profile-68 Value codec and grants.
Both branches of a pending then reaction retain the registration compartment.
For an intrinsic result capability, check this compartment against the result
Promise's home even when both handlers are callable.
The home used to run a stored handler is resolved when the job is queued.
Resolve finally wrappers through their callback and constructor cells and continuations
through their saved result or reason.
Keep the Promise.all controller distinct from allSettled and any controllers.
A callable element leads to its controller.
A live controller retains its home, required result and resolver cells and filled values.
Validate the callback identities in the slot indexes against their reverse coordinates.
A reverse callback index alone cannot make an unused callback a live guest object.

An internal reaction handler ID uses a reserved selector.
Record its private object header independently of the ordinary guest ObjectId namespace.
Only the exact single-byte handler header with its properly framed address qualifies.
An ordinary guest reference to such an object cannot be justified by a scheduler edge.
The pending reaction, private brand and capture must agree before the capture is used.
Follow a close handler to its saved iterator, and a result handler to its result capability.
An async-generator drain also requires its distinct verified generator owner.
An unmatched private header, reaction or capture blocks graph verification.

The async-generator object owns its registered home and any activation or drain named
by its current state, along with each queued request's result capability and argument.
A queue's by-capability reverse record verifies a coordinate without creating a root.
A pending reaction can reach the generator through the activation that resumes it or
through a private handler and its active drain.
A drained or suspended generator has no independent ordinary async-function root.
Use the exact profile's committed header checks and reject runnable Await selectors
in a quiescent writer.

For the paired diagnostic, advance the verifier by one indexed relationship or
one phase transition at a time.
Finish the scheduler checks before verifying private handlers, and finish the handler
checks before checking drain ownership.
Stop on an unimplemented activation or a failed join.
The fixture's source reads and marker steps have independent grants.
Do not treat an in-memory diagnostic step count as full scratch byte accounting or
as qualification of the production projection budget.

### Generator activation verification in format 68

A synchronous generator owns its suspended slots through its object identity.
An async generator names a continuation allocated from the scheduler identity space.
A pending resume and its Await-owner record must agree on the Promise, reaction
index, activation and compartment.
No generator slot, reverse literal owner or pending request creates an ordinary
async-function root.
Check the status, activation, exact site and saved dimensions against the admitted
Code, including the distinction between a plain yield and a delegated yield.
Verify a delegate or close companion only in the corresponding mode.
The stored acquisition offset of an async delegate matches the verified suspension offset.
Check each literal reverse owner against an in-range slot of a verified frame.
A completed generator has no suspended activation.
Include a parked and an executing generator, each owning the sole path to a
registered object, and drop or resume that path on both native backends.

### Iterator cursors and RegExp companions in format 68

An active array iterator retains its receiver, including its contents.
After exhaustion the detached cursor contributes no such edge.
Check each copied string's chunk extent and reject a cursor splitting a surrogate pair.
For a RegExp, verify the saved source and flags under the admitted pattern profile.
Verify the initial property position, reverse index, descriptor and enumerability of
`lastIndex` even when the guest has assigned it an object.
The descriptor retains that object only through its owner.
A diagnostic may re-read those exact companion addresses through their saved
predecessors on the same borrowed source, subject to the fixture read grant.
This does not establish a production bound on pattern compilation or scratch work.

### Class and private state in format 68

Apply the [class and private execution roles](native-reclamation-execution-61.md)
to the format-68 diagnostic.
Follow the constructor to its prototype and lexical scope, each method and element
arrow to its constructor, and each computed Symbol field key from that constructor.
An installed private element retains its declaring scope and any field identity
through the receiver, including a native receiver when admitted.
The scope retains the class authority and the methods in its verified prefix.
It does not retain instances through their private record addresses.
For a completed derived class, match the derived opener and constructor role to
the same verified class plan, including the default constructor case.
Each derived activation scope belongs to a completed explicit derived constructor.
It retains the constructor, effective new target and initialized receiver, if any.
A derived arrow retains its exact activation scope after the constructor's capture
prefix and must agree with its verified creation site, Code, compartment, global
and captured new target when present.
Carry the bound constructor identity through this check even when multiple classes
originate at the same Code site.
A private activation scope cannot itself be the guest receiver.
For an effective new target, follow bound constructor targets within the same
call-depth allowance as native dispatch, without executing guest code.
The terminal callable must independently pass its own role and authority checks.
An ordinary bound function can still exist without qualifying as this operand.
A suspended activation owns its class builder or heritage slot.
Preserve the exact activation kind, slot and constructor or scope when checking
the reverse owner, which adds no edge.
Check the class count of every verified async function, generator and async
generator frame, including frames with no observed class records.
The count of distinct forward slots must equal that of the verified site.
Require each slot to be within that extent, with one stage and the exact reverse
owner for that stage.
Check one slot at a time, matching the full typed activation and its saved scope
at the verified depth.
The native frame limits bound one comparison to 256 captures, a parameter scope
and at most 256 local scope positions.
Neither a reverse owner nor a suspended generator acts as an independent root.

While evaluating a derived heritage expression, retain the ordinary lexical scope.
Check its uninitialized immutable class name when present, the derived opener and
zero discovery progress.
That scope has no private authority and cannot be shared with another formation.
After formation, retain the building constructor from the activation.
Match its Code, function, compartment, global, opener, discovery ordinal and full
capture prefix against the saved scopes, omitting absent scope slots.
Verify the already visited method and computed-key prefix against the class plan.
A completed or abandoned constructor cannot have a parked owner.
Keep escaped abandoned scopes and their installed private method prefix, without
assuming that subsequent class elements were evaluated.
Until the Code plan, lifecycle, installation prefix and activation joins succeed,
these remain local candidates and cannot establish membership.

### Suspended slot selectors in format 68

Use the same verified Code and saved slot rules for ordinary async functions,
generators and async generators.
Match lexical scope presence to the opener at the selected site, after the exact
captured scopes and parameter scope.
Require matching iterator and pattern acquisition offsets and adaptation modes.
Check pending completion signatures in their saved order against the site's permitted
paths, including the loop-close form where applicable.
A structurally valid slot or a count match alone does not discharge these checks.

### Realm template sites in format 68

A [template site](script-template-literals.md) roots its exact Code and cooked Array
within the persistent Realm.
Follow the cooked Array's own frozen `raw` descriptor to the raw Array.
A cache entry supplies no additional compartment grant.
Match the function and instruction offset to the verified TemplateObject operation.
Verify the two distinct frozen arrays, their segment values and exact index companions
before reporting membership.
Sharing equal strings does not permit sharing arrays across different sites.

### Proxies and revokers in format 68

Read the saved Proxy kind and links directly, without calling traps.
A live Proxy retains its target and handler.
An active revoker retains the matching Proxy, even if the guest has dropped every
other reference to that Proxy.
Revocation removes all three links while retaining the Proxy's call and construct kind.
A guest reference to an inactive revoker cannot keep a former Proxy alive.
Validate endpoint brands and issuance, the unique active revoker for a revocable
Proxy and the absence of incompatible ordinary state on Proxy headers.
The revoker's own ordinary properties remain independent of its private link.

### Writer-bound point directory in format 68

As a first [bounded projection step](../nodes/finalization-native-reachability.md),
build a disposable directory of re-read obligations over one logical writer inventory.
The owner borrows the exact source for the directory's entire lifetime.
The application cannot supply or restore a cursor, replace the workspace or attach it
to a writer reopened at the same revision.
An in-memory writer may use an ordered map.
A SQLite writer uses a private temporary database with a primary-key lookup.

One advancing call returns one point for classification and atomically records its
namespace, key, body width and strict predecessor together with the cursor transition.
The directory retains no body, decoded program or guest value.
An exhaustion transition closes the directory to new entries.
Compare the previous position before installing either transition.
If a scratch transaction cannot be settled, invalidate the handle and rebuild from
the still-live writer before attempting further work.
Dropping the directory or its source grants no permission to edit the heap.

Check the live source on every funded call.
Charge source work separately from the directory insertion, cursor comparison and
update, or exact lookup, including framing, bounds and returned predecessor bytes.
A short allowance can defer after a source read without changing the directory.
Bound any variable-width scratch result before materializing it.
Only an exhausted directory can answer an exact point lookup.
Check the stored width against the requested maximum before fetching a body.
Use the recorded predecessor on the pinned source and require the returned address
and width to agree exactly.
A missing directory entry describes the inventory only.
It provides no evidence of object liveness, graph completeness or cleanup eligibility.

Compare both adapters against an independent logical walk, including an edit that
shadows a committed point, an insertion, a deletion, and changed point widths.
Exercise zero and short allowances, storage failure and retry, mismatched scratch
positions, wide predecessor keys, empty images, rollback and fresh source acquisition.

### Spread builders and arguments in format 68

An active suspension retains each spread builder named by its verified slot.
The builder retains stored entry values, plus the saved callee for a call or
construction and the receiver for a call.
A builder's owner record never roots the activation.
Require the [spread execution contract](native-reclamation-execution-61.md)
in both directions, including the exact frame family and slot ordinal.
A dense storage index and a logical Array index can differ because an Array
literal may skip elements.
Check strict logical order without expanding holes and check each activation's
total entry and byte bounds independently of each builder's limits.
Reject an executing builder at a quiescent checkpoint.

Strict arguments objects are unmapped.
Trace their indexed values through ordinary descriptors and require the permanent
restricted `callee` accessor selected by the admitted manifest.
There is no reverse mapping from an arguments object to a parameter binding.

### Property, enumeration and endpoint joins in format 68

A property contributes its references only after checking its descriptor, shape,
insertion slot, reverse position and enumerable marker in the same view.
Insertion ordinals may contain holes after deletion.
Check ordinary prototype chains for cycles, retaining a verified tail for reuse.
Stop before a Proxy's exotic prototype operation and never query a guest trap.

For a suspended `for…in`, trace the current receiver through its cursor.
Verify the cursor's reverse address against the saved slot and its acquisition site
against verified Code.
Reconcile snapshot and visited-name counts and exact visited and seen names.
These scalar details establish consistency without retaining past receivers.

Check all referenced dynamic Symbols and guest objects against the matching typed
metadata or header and allocation frontier, including weak and unmarked endpoints.
Private handlers and derived constructor scopes cannot satisfy an ordinary guest
object reference.
A derived scope may still be reached through its verified activation.
Retain the guest role of objects in named roots and global lexical bindings until
the authority check, even if another edge reaches the same object as a private scope.
Check each distinct such object once, independently of how many names refer to it.
Check each declaring compartment once for lexical and global name records,
including uninitialized and primitive bindings with no outgoing edge.
Use the ordinary authority successor and validation charges for these obligations.
A failed check prevents freezing the graph.
Check the guest role even for an Array Iterator receiver, active Map keys and
values, Set members, WeakMap values and holdings of active or cleared cells.
A dead key or an unmarked owner does not excuse a malformed value.
A registered Symbol is live by its verified reciprocal registry entry.
A matching description alone gives a fresh Symbol no such path.
