---
id: script-aggregate-error
kind: registry
target: rust
depends: [script-native-errors, script-iterators, ecma262-native-errors, intrinsic-manifest-v12, object-descriptors, heap-point-records, aot, meter, turn, browser, test262, script-spread]
affects: [LANG-PROFILE-1, INTRINSIC-SHAPE-1, REALM-DETERMINISM-1, HEAP-RECORDS-1, HEAP-ROOTS-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-RESOURCE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# AggregateError construction

Use ES2025 [AggregateError][aggregate], [GetIterator][get], [IteratorStepValue][step],
[IteratorToList][list] and [CreateArrayFromList][array].
This profile activates the existing standard constructor for guest calls and constructs.
Promise.any and other engine producers remain separate release work.
Public Reflect.construct, class syntax and runtime compilation keep their inherited dispositions.
Internal Construct supplies distinct effective newTarget for testing and for reuse by future entries.

## Profile and authority

| Profile and artifact ABI | Wire | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| AggregateError (27) | 1 | 1 | 134217727 | 27 | `pigiron-script-work-27` | `locked-realm-bootstrap-v12` |

Require exactly bits zero through twenty-six.
Artifact byte offsets 10–11 are `1b 00` and offsets 16–19 are `ff ff ff 07`.
Inherit profile 26 grammar, bytecode, verifier, checkpoint framing and v12 manifest table and digest.
Apply the new tuple to fresh lineage provisioning, trusted compile, artifact verification,
admission, grants, execution, publication, reopen and native/browser transfer.
Earlier formats retain their exact artifact, heap, grant and work interpretation.
There is no relabeling, fallback between tuples or implicit checkpoint upgrade.
The [consumer extension](consumer-message-delivery.md) registers the complete
`27+consumer-invoke-1` tuple. The pin and issuance codecs are inherited.

Retain both compartment grant namespaces in Execution space.
The trusted administration path uses `admit:` and guest receiver admission uses
`admit-guest:`. Append the target compartment ID as u64 big-endian and the 32-byte source
digest. Each grant still holds the artifact digest, which is the key in Code space.
Resolve the target namespace before lookup and require the artifact's exact source, identity
and profile under the inherited gates. Legacy administrative grants keep their namespace and
codec, with their own tuple and authority. A predecessor grant or an artifact behind a
different target's grant supplies no profile 27 authority, even for identical source bytes.
A runtime-only reopen uses the committed grants and verified artifacts without compilation.

## Guest operations

Use the effective newTarget and constructor kind rules of
[Native Errors (26)](script-native-errors.md), including ordinary prototype Get with the
original receiver, realm fallback for primitive values, and bound wrapper substitution.
Direct call uses the active canonical AggregateError as newTarget and ignores the call
receiver for allocation. Bind, aliases and inherited admitted call paths use the same entry.
The three input slots are errors, message and options in order, with absent slots undefined.
Additional arguments have only their caller evaluation effects.

After prototype selection, allocate a fresh extensible ordinary object with the Error brand.
Then convert and define message, then install cause, using the inherited phases and debits
for the second and third arguments, respectively. Those phases complete before any attempted
Get of the errors iterable's Symbol.iterator. Their abrupt completions bypass consumption.
That ordering applies even if the errors argument is missing or intrinsically noniterable.

Apply synchronous GetIterator to the original errors value, including ordinary method
lookup on primitives, then IteratorToList as specified by the
[shared synchronous protocol](script-iterators.md).
All inherited synchronous providers and guest-defined iterables work through the same
protocol. Acquire once, capture next once and use the iterator as receiver for each step.
Use a separate done outcome and preserve every yielded value, including undefined,
duplicates and exact reference identity. Truthy done skips the value read.
No IteratorClose is performed by this constructor, on normal exhaustion, on abrupt
acquisition or step, or on engine failure. In particular, there is no lookup of return
when done/value Get or next call throws. Reject missing/noncallable iterator method,
non-object iterator return, unusable next at the step, or non-object next result via the
inherited TypeError channel. Preserve guest-thrown values exactly.
The algorithm uses no array-like length, numeric-index, constructor or species shortcut.

After normal exhaustion, create a fresh intrinsic Array in the active builtin's realm, using
the shared Array.prototype for the isolate and the final list length.
Define ascending own dense indices as writable, enumerable and configurable data properties.
Use the Array length descriptor and normal Array bookkeeping.
Define the AggregateError's own errors data property as writable, non-enumerable and configurable.
None of these definitions invoke guest setters, Array or another user-visible constructor.
Own non-index property order on the AggregateError is message if present, cause if present,
then errors. For example, with all three present, Object.getOwnPropertyNames returns
["message", "cause", "errors"] and Object.keys returns an empty array. It has no built-in stack. The Array is independent of the input.
Code may later mutate, redefine, delete or harden the property and Array under ordinary rules.
The Error brand persists independently of prototype and descriptors.
The locked AggregateError.prototype and descendants made by ordinary allocation lack that brand.
The inherited generic Error.prototype.toString and built-in Error tag apply as in profile 26.

When NewPromiseCapability uses this constructor, the actual guest-visible executor function
occupies the errors slot, with undefined message and options. Use the same newTarget,
construction and synchronous protocol. Never inject an empty array, stringify the executor
as a message, or invoke it solely because it was passed as errors.
The default executor has no iterator, so construction fails at acquisition and capability
verification is not reached. If ordinary lookup/callbacks supply a working iterable and
construction succeeds, the inherited capture verification runs with its usual rules and debit.
This path adds no Promise.any behavior.

## Encoding and persistence

Keep both canonical intrinsic references `07 11` followed by the UTF-8 bytes of
`AggregateError` or `AggregateError.prototype`. These identities and frozen descriptors
already exist in v12. The new object kind uses the single byte `19` as the complete value at
Heap key `01` + object ID as u64 big-endian. Admit it only under profile 27 and its consumer
variant. An instance Value is the existing `06` + object ID. No compact selector is added.
Reject a trailing byte on the `19` header and continue to reject `08 05`, `07 0f 05` and
`07 10 05`. Distinguish the header value from the Heap Set order key prefix `19` and from
any opcode or Value tag with the same byte.

With no prototype override the header selects the canonical AggregateError.prototype.
For a non-default effective prototype use the inherited Heap override record.
Use the ordinary Object and Array descriptor, length, integrity and tracing rules.
Trace the result Array, its values, the optional cause and any override through ordinary
references, with alias/cycle preservation. The errors property is ordinary data after
initialization. A missing, redefined or non-Array errors property on a committed instance
therefore supplies no evidence of corrupt storage by itself.
Reopen restores the original IDs, brands and descriptors without iteration or coercion.
Reject unsupported profile or malformed header through the existing format/storage
boundary before dependent guest work on that object.

The live constructor instance, iterator record including captured next, and list values
are execution roots while needed. Release temporary roots when their use ends.
The synchronous list adds no persistent auxiliary records, continuation slot or Script
suspension. A callback may return a Promise as an ordinary value.
Backend waiting within the operation resumes the same phase without replaying guest work or
credits. Caught guest throws retain already executed guest effects under the inherited
rules, while a failed delivery rolls back the inherited scope, including nested effects,
cursor advances, jobs, staged records and output. Commit only at normal delivery boundaries.

## Work schedule

All profile 26 debits remain in force. Apply its complete ordinary Error entry, newTarget,
allocation, message and cause schedule, then apply these phases:

| Phase | Credits and ordering |
| --- | --- |
| Acquisition and step | Inherit synchronous protocol credits, lookup edges and ordinary call charges in full. Charge every attempted step, including exhaustion. |
| List append | After obtaining each yielded value, check the retention limits below, then debit one before retaining the entry. No append or debit on exhaustion. |
| Array creation | After normal exhaustion, debit one before allocating the fresh Array with final length. |
| Array indices | In ascending order debit one per own index definition plus ceil(value UTF-16 units / 64) for a String value, before staging the descriptor. |
| errors definition | Debit one before staging the final ordinary descriptor. No separate return debit. |

Use the [iterable spread](script-spread.md) retention scale with separate counters for
AggregateError. Limit each invocation to 65,536 entries and 8,388,608 canonical Value bytes
and all live AggregateError lists in a delivery to 131,072 entries and 16,777,216 canonical
Value bytes. These limits are inclusive. Count the width in the existing canonical Heap
Value encoding, excluding surrounding descriptor, point and record framing.
For a String this is one tag byte plus twice its UTF-16 length. Count each retained
occurrence, including repeated strings and references. Count references by their own value
width without traversing their targets. Width calculation uses the type and stored length
or bounded canonical name metadata. It does not encode or copy the yielded payload.
Compute and validate the projected totals with bounded arithmetic before list reservation
or append. Check the invocation and delivery entry limits first, reporting
`aggregate-error-elements`, then the invocation and delivery byte limits, reporting
`aggregate-error-bytes`. These limits precede the append debit, including when both fuel
and a limit would fail at that point.

Obtain each step outcome first, even at either limit. Done succeeds and a guest step
throw propagates. A further yielded value that exceeds a limit fails as uncatchable resource
before retention, with all effects rolled back under the delivery rules.
Reentrant constructors share the delivery counters and each tracks its own totals.
Check and update those totals with constant work per append, independent of call depth
or backend. Retain the checked value by ownership transfer or an equivalent rooted
reference. Any early spill or representation choice must preserve these logical reservations
and cannot cause size-proportional copying or encoding at the one-credit append point.
Reserve no Array identity or Array index records before normal iterator exhaustion.
During Array creation, release an entry's scratch reservation after its index descriptor
is staged. After a guest throw, release all remaining reservations before routing the
throw to guest code. On delivery failure discard every reservation with the delivery.
Check inherited transient allocation and staged delivery limits as well.
Use the inherited string bounds, ordinary array bookkeeping,
call-depth and prototype lookup bounds. Backend or allocator faults use their inherited
engine/storage channels. Compare logical credits across backends and cache states.

For own-data protocol properties, absent message/options, canonical newTarget and
preexisting custom iterator/result objects, the following totals exclude caller operands,
opcodes, bound wrapper work, guest calls and abrupt routing. Include both acquisition
reads as applicable. A successful n-value run costs 9 + 5n plus String storage surcharges.

| Probe | Relative credits |
| --- | ---: |
| Own Symbol.iterator set to undefined | 4 through TypeError |
| Acquisition succeeds and next returns a primitive | 6 through TypeError |
| Acquisition succeeds and first result is done | 9 |
| One non-string value, then done | 14 |
| One 65-unit String, then done | 16 |
| First value getter throws | 8 plus getter through the throw |

For the default NewPromiseCapability executor path, exclude outer method, caller opcode,
species and abrupt routing. From executor creation to failure charge one for executor
setup, then entry, allocation, protocol acquisition, iterator read and every followed
prototype edge under the usual walk. No capability verification credit is due when
construction fails. Validate this relationship against an ordinary invocation with
the same executor object and prototype chain.

## Conformance adapter and acceptance

Extend the profile-26 branded guest throw classifier for profile 27 in both directions:
the new header participates in the brand check, and the canonical AggregateError constructor
is a recognized data-descriptor value on any branded error's visible chain.
Classify the visible canonical constructor using only stored descriptors and canonical
manifest data. A forged ordinary object stays unclassified. Accessors cause no guest
effects and classify as null. Earlier profile results retain their own classifier semantics.

Use these additional vectors with ordinary protected and unhandled delivery paths:

| Probe | Required observation |
| --- | --- |
| Call and construct via canonical, alias and nested bound targets with `[undefined, obj, obj]`. | Fresh branded results and fresh dense Arrays each time. Indices 1 and 2 are the same obj; index 0 is own. Verify both frozen chains, Error tag, constructor length 2, and property flags and order. |
| Read via array hole with inherited value, overridden iterator, custom non-array iterable, Map, Set and String with a surrogate pair. Borrow Array.prototype.values for a supported Uint8Array via a guest iterator method. | Actual inherited or overridden protocol controls values. For String, the surrogate pair is yielded as one string. Compare provider identity and order with ordinary synchronous consumption. |
| Distinct newTarget getter returns an object with throwing errors setter, then repeats returning null. | Getter runs before message/options and sees newTarget. Normal result uses the override and creates its own errors data without setter execution. Null uses canonical default and no override. |
| Message coercion changes options' cause; cause getter changes iterator method; next is replaced after capture; final done is a truthy object with throwing value getter. | Trace is prototype Get, message coercion, cause Get, iterator Get/call, next Get, captured next call, done/value Get, captured next call, done Get. All getter and call receivers are the original ones for each phase. Constructed Array uses only the yielded value. |
| Throw distinct objects from prototype, message, cause, iterator Get/call, next Get/call, done Get, and value Get in separate runs. Give iterator a logging, throwing return getter. | Each run stops at the chosen event with exact guest throw identity, retains earlier guest side effects if caught and observes zero return reads. Cover malformed protocol results with TypeError, and missing errors after message/cause effects. |
| Force a logical limit using 65,536 yields followed by done, step throw, then an extra yield in three runs. | First succeeds with that length. Second preserves the step throw. Third fails with the named resource before append. A callback catching or using finally cannot continue the failed delivery. |
| Yield the same 65,536-unit String 63 times, then a 65,504-unit String, then done. Repeat with one further undefined, and separately replace done with a guest step throw. | The first succeeds at exactly 8,388,608 canonical Value bytes. The extra undefined reaches `aggregate-error-bytes` before its append credit even though the element limit is distant. The guest step throw retains its identity, releases the list and runs no Array debit. |
| Retain exactly 8,388,608 bytes in each of two nested constructor calls. Reenter a third from the inner next callback and have it yield undefined. Also run a control where the third is empty. | The single extra byte hits the shared delivery cap before paying for the append. The empty third succeeds at the shared byte limit. Retrying the failed delivery starts with clear scratch totals. |
| Repeat tight-budget cases at exact credits and one short, including final exhausted step, Array allocation, a String index and final errors definition. | A failing debit precedes its work. Rollback removes earlier guest and engine effects together. Reopen and retry with the control budget and compare frontier, state, outputs and logical credits with continuous execution. |
| Persist instances with shared entries, a later cycle, a hardened Array and an overridden prototype. Carry one instance through a rejected Promise handled in a later delivery. | Exact identity, brand, integrity, descriptor flags and prototype survive SQLite reopen and native/browser transfer, with no callbacks replayed. A later overwrite or deletion of errors also survives. |
| Throw a default AggregateError, override its visible constructor to RangeError, then throw a branded TypeError with visible AggregateError. Include accessor, null prototype and forged controls. | Adapter reports AggregateError, RangeError and AggregateError respectively; controls report null without accessors. |
| Exercise plain/consumer 27 plus plain/consumer 26 across all supported stores, unchanged legacy administrative grants and guest receiver grants. Corrupt a 27 header to `19 00`, inject `19` under 26 and mix grants/artifacts. | Exact format and namespaces survive export/import and cold runtime-only open. Unsupported combinations fail before the tested code publishes effects. Predecessor still recognizes its canonical intrinsic reference with its inherited execution disposition. |

For Test262, preserve the pinned corpus, effective selector and
[native-errors-development shard](native-errors-test262.md).
Compare full reports across profiles 26 and 27 using identical selector and corpus digests,
and compare the shard records with their corresponding full-run records.
Report AggregateError separately, retaining all 50 prefix variants, 23 selected strict,
26 excluded and one unclassified for that selector.
Keep the selected staging compartment fixture separate from prefix totals.
Preserve the official harness and report its observed status. The documented profile 26
baseline has 23 official harness errors in this prefix. Test unchanged upstream bodies
with the already documented reduced harness and report those and raw guest/internal
vectors separately from official results. Attribute remaining failures to the actual
constructor, harness, locked primordial or independent missing dependency.
In particular preserve the existing unclassified runtime-compilation applicability review
and distinguish class, public Reflect.construct, Proxy, and Function requirements.
A green raw vector or reduced-harness outcome supplies no official Test262 pass.
Run focused native and browser qualification after the spec is implemented.

[aggregate]: https://tc39.es/ecma262/2025/multipage/fundamental-objects.html#sec-aggregate-error-constructor
[get]: https://tc39.es/ecma262/2025/multipage/abstract-operations.html#sec-getiterator
[step]: https://tc39.es/ecma262/2025/multipage/abstract-operations.html#sec-iteratorstepvalue
[list]: https://tc39.es/ecma262/2025/multipage/abstract-operations.html#sec-iteratortolist
[array]: https://tc39.es/ecma262/2025/multipage/abstract-operations.html#sec-createarrayfromlist
