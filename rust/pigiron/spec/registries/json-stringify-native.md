---
id: json-stringify-native
kind: registry
target: rust
depends: [json-guest-family, json-guest-qualification, meter, turn]
affects: [JSON-STRINGIFY-SETUP-1, JSON-STRINGIFY-VALUE-1, JSON-STRINGIFY-TRAVERSAL-1, JSON-REVIVER-1, JSON-AUTHORITY-1, JSON-WORK-1, JSON-RESTART-1]
---

# Native JSON traversal and stringify schedule

This registry specifies the candidate VM schedule for the successor.
It uses the [edition 16 algorithms](../upstream/ecma262-json-stringify.md) and the
[qualification inventory](json-guest-qualification.md).
The assigned profile tuple must authenticate this schedule and its limits before activation.
The predecessor keeps its prior dispatch and schedule.

## Shared native JSON limits

Place the ledger on the active VM, alongside the existing descriptor-key and call-depth counters.
A JSON activation uses the caller's budget, delivery overlay and active compartment.
It keeps its own frames, snapshots, callbacks and output.
The ledger sums live reservations across all active parse, reviver and stringify work, including
when guest callbacks suspend an outer operation and enter another JSON operation.
Reservations leave with their owner on completion, ordinary throw or stop.
The ledger starts empty for each delivery and must be empty at publication.

| Limit | Units and scope |
| --- | --- |
| Active JSON calls | 32 across the VM, including setup, callbacks and completion. The inherited guest/native call-depth ceiling of 64 applies independently, including to intervening calls that are unrelated to JSON. |
| Open frames | 256 across the VM, counting one per open parser, reviver or stringify container. Setup, root holder, scalar visits, and pending parent cursors require no additional frame count. Depth 256 is available when the operation runs alone. |
| Snapshot or property list | 65,537 retained String keys and 1,048,576 retained key code units each. The stored own-key scan separately caps occupied slots at 65,537, including ignored slots. |
| Retained keys across the VM | 131,074 entries and 2,097,152 key code units. A shared replacer list counts once. Work to visit its keys still applies at every occurrence. |
| Stringify result | 65,536 UTF-16 code units per call, including temporarily detached child output, emitted names, delimiters and indentation. Check the same ceiling for every new JSON-owned String. |
| Live native JSON storage | 16,777,216 logical bytes across the VM, including all categories below. |

The activation limit bounds native states held across reentry, including direct calls to JSON as a hook.
The frame limit uses the existing prototype-walk ceiling as a bound on native container nesting.
The key limits match reflection and descriptor snapshots.
The live byte limit matches the reentrant AggregateError list limit, and the output limit
matches PigIron's existing String code-unit domain.

For stringify, account for 128 bytes per activation; 128 per open frame including its current
holder reference, cursor and child links; 32 per other work entry (key, ordinal, sort cell,
dedup bucket or output segment); two bytes per owned UTF-16 unit; one byte per raw
encoded byte retained for a native read or write; and the canonical encoded width of each
standalone retained value, including an argument copy or adopted callback result;
and eight bytes for each cached property-list hash.
Count copies in both the source and destination until one is released.
Count String units in a standalone value through its encoded width alone.
Count borrowed input and callable arguments by reference in native state.
An unchanged borrowed argument already belongs to its caller and incurs payload storage only
when copied or encoded.
Ordinary VM operand, call and callback execution state remains subject to inherited limits.
For working buffers, count reserved logical slots and payload sizes, including scratch at the
same time as the source. Use chunks or indexed arenas bounded by these reservations, with
no unbounded geometric growth, recursive destruction or allocator-dependent fuel.
A public String returned by a callback is already created under the ordinary VM path.
Check and reserve the exact width as it transfers to JSON ownership, without cloning it on
return. Preserve an abrupt call result with its original value and skip result admission.

Use checked size arithmetic and check applicable limits in table order before debiting work
that would exceed a limit. Then reserve, debit and perform that work.
A failed debit takes the schedule's ordinary fuel stop path.
For a property of unknown width this check occurs after the fixed header read and before
payload transfer. Report resource stops as `json-activations`, `json-frames`,
`json-own-properties`, `json-key-count`, `json-key-code-units`, `string-code-units`,
or `json-live-bytes` according to the failing bound.
A reservation held across a guest operation must be observable to a nested JSON call.
A quota check must precede each native allocation, variable record transfer or copy it covers.

## Setup and guest boundaries

Enter through the manifest's native dispatch for `JSON.stringify`, say in `vm/json.rs`
with a dispatch arm in `vm/realm/library.rs`.
Retain the existing native dispatch charge and call-depth handling.
Ignore the receiver. Test callability before testing whether the replacer is an Array.
Reuse the admitted `IsArray` operation from `vm/array_methods.rs`, including the native
`Array.prototype` identity. An Array's length is a single normal Get followed by ToLength.
Keep the length as an integer cursor bound; it never serves as a reserve or an allocation size.
After setup finishes, allocate the standard ordinary holder and define the empty String
as a writable, enumerable, configurable own data property with the original value.
Reuse `define_own_data_property` for the definition; no assignment or prototype setter applies.

For each possible replacer Array member, Get the index in order with the same Array receiver.
Recognize String and Number values and their genuine object slots, including slot-bearing
native prototypes. Detect slots through fixed metadata and the manifest rather than
unboxing to check type. Coerce Number primitives and accepted boxes to String, then dedup
by code-unit equality. String primitives move into the candidate buffer without conversion.
Keep the first occurrence in insertion order. Presence of an empty list suppresses ordinary
key selection.
Only after the list is complete, apply ToNumber to a space box with NumberData or ToString
to a space box with StringData. For a Number truncate and clamp to 0 through 10, including
the infinities. For a String copy at most ten raw units into an inline buffer.
Ignore other space arguments. A space is not quoted or normalized.

For each root or descendant visit, use the following ordered operations.

1. Get the current value with the actual holder as receiver.
2. For an Object or BigInt primitive GetV `toJSON`. Call it if callable with the value as
   receiver and the String key as sole argument.
3. Call the saved replacer, if any, with the holder as receiver and the String key and
   transformed value as its two arguments.
4. Recognize scalar slots again. Apply ToNumber to Number boxes and ToString to String boxes.
   Extract BooleanData directly. A genuine BigIntData brand selects the BigInt TypeError arm
   because no further hook can observe the payload here. PigIron authenticates presence and
   validity of the immutable companion through its existing object construction and
   checkpoint validation. The native operation uses fixed brand metadata to select this arm, with the same
   result for all validated payloads.
   Symbol boxes continue as objects. A fake box with the prototype of a real one keeps its
   ordinary semantics.
5. Emit the selected scalar, report undefined, throw for a remaining BigInt, or enter a
   non-callable container. Do not run a second toJSON lookup on a replacement.

Use normal `Vm::is_callable` and `Vm::call` for guest closures, natives and other admitted
callables. Capabilities pass through the ordinary checks.
Preserve the exact receiver, argument count, current overlay and inherited call accounting,
including closure home, queued jobs and outbound effects.
Use the ordinary guest error path for abrupt completion and leave scheduled publication
and rollback to the existing delivery path.
An abrupt completion skips all remaining phases, even member output whose child threw.

Use the guest Get operation for each object visited during lookup, retaining the original
receiver for inherited accessors. Use the JSON quota for the returned value and the same
bounded descriptor reads as bulk descriptor conversion.
Pass a current ledger allowance through the descriptor pre-copy probe,
reserve the packed record and decoded result before transfer, and adopt the result after
dropping the record. The packed read uses `read_bounded_with_probe` and existing
`DescriptorValueRead::Get` validation and inherited String/BigInt charges.
Use a separate extent for the temporary packed record and its decoded Value where both
are live. Probe and copy at most one selected packed descriptor at a time.
Keep the quota check in the backend probe on committed and staged reads, with the same
refusal path. Bounded header reads for array length and shape, slot tags, brands,
prototype references and accessors use their fixed profile widths. Pay the Get debit,
including inherited edge debits, before the corresponding lookup. JSON data-property
definition and reviver write-back reserve their encoded records and derived keys before
staging through the inherited property operation. Hold reservations until staging returns.
Write-back also preflights every existing descriptor inspected by Delete or CreateDataProperty,
including a large old data value with a tiny replacement. Probe its header and reserve and
charge any needed packed transfer and decode before copying. If only attributes are needed,
use the bounded header and skip the body. Preserve the exact descriptor semantics, including
SameValue when the definition requires it, and the ordinary false-completion path.
Reviver replacement always requests all three ordinary data attributes.
For a stored own property this requires only presence and Configurable, never the old value.
Deletion also requires only Configurable. Keep the inherited BigInt width debit from
the bounded descriptor header and skip copying the old packed record or decoded payload.
These write-back operations return false for normal descriptor rejection, including
nonextensibility, incompatible attributes or a missing integer-indexed element on definition.
An in-bounds integer-indexed definition still performs ToNumber and propagates its abrupt
completion, even when that completion is a TypeError. Deletion never coerces that element.
If deletion moves the last dense key slot, preflight its stored width before transfer.
The shared key selector accepts the current remaining key and live-byte allowances.
It performs no guest calls and returns ownership of the selected key entries and units.
For String write-back let K be the descriptor point-key width (9 + twice the name width),
S the indexed suffix width (K − 8), and R the reverse point-key width (K + 1).
Reserve each copy group before debiting B of each member in sequence.
The groups remain reserved until the operation returns.
Both ordinary operations start with the descriptor probe key K.
An admitted definition adds the Enumerable key K and the encoded value width.
For a new own key also add S, R, the slot body K, and the staged reverse key R.
An admitted deletion adds S, R, S, R, the selected slot body K, the staged reverse key R,
and the Enumerable key K.
If the last slot moves, add its body width and both its reverse point-key widths.
Each width is derived from the stored slot header before the body can be copied.
An admitted byte-view definition performs its bounded numeric conversion before
reserving the fixed 4,096-byte write page and debiting B of that width.
An abrupt conversion or logical rejection skips that page work.
The bounded accessor descriptor carries only fixed references. Charge its invocation as
a JSON-requested Call and admit the getter result once, through the same call adapter
used for explicit hooks. Use one extra JSON-owned key copy for each explicit hook that
receives a key, after checking its exact encoded width and paying the String copy debit.
Synthesized one-code-unit String values and virtual Uint8 numerics follow the same path.
For a byte view, reserve the Number's width and charge the indexed Get before the page read;
the integer-indexed miss rule still suppresses prototype lookup. Read the selected byte on
each visit after earlier callbacks and never retain a page across a guest call.

Share the ToPrimitive algorithm in `vm/values.rs` with the bounded Get/Call adapter for
the `@@toPrimitive` and ordinary methods. Reserve the canonical hint String by encoded
width before copying it and hold its reservation through the call, including JSON reentry.
Preserve Symbol lookup, callable checks, hints,
fallback ordering and first abrupt completion. Use ordinary ToString (including BigInt)
or ToNumber (including Symbol and BigInt TypeError) on the resulting primitive.
For String-to-Number reserve `3 * input_units` bytes for the temporary UTF-8 representation
before the existing `number_from_string` path, in addition to the source. For BigInt-to-String
reserve `4 * limbs` bytes of magnitude and 4 bytes per base-billion digit chunk
before each reservation or write. Reuse the existing division and debit schedule from
`bigint_decimal`, with the ordinary String ceiling and an exact output reservation before
building its UTF-16 result. Use paid bounded tape chunks for the digit storage.
For finite Number rendering use `number::decimal` under the selected profile.
It has fixed binary64 scratch, no guest callbacks, and gives `0` for either zero.
Use the inherited converter for Number-to-String in setup and box coercion as well.
String coercion may move an owned String result instead of cloning it, while charging the
same scheduled read and copy work. Slot reads for `String.prototype` and scalar native
prototypes use their canonical metadata; genuine String boxes preserve exact raw units.

## Enumerable own-key selection

Use the reflection shape and index order from `heap/property_index.rs` and
`vm/realm/reflection_keys.rs`, and the Enumerable projection used by `heap/for_in.rs`.
Reuse this selector for reviver object entry.
Use a successor-only bounded slot walk. The current reflection scanner decodes a key and
builds its reverse index before a caller can apply a size limit.
The new scanner first preflights occupied slot count from the fixed index header.
For each slot, probe record length, ordinal and key tag before payload copy.
Reject malformed or over-limit widths before reading a body.
Reserve temporary bytes for the slot, decoded units and derived reverse-index and
Enumerable point keys, and charge for the variable widths before constructing them. Reuse the temporary material for
any nonenumerable key check without ever reading that key's property value.
Validate the reverse index and ordinal, ignore Symbols, and probe Enumerable through
the one-byte projection without transferring a String-valued descriptor.
For an enumerable name, apply retained key quotas before moving the decoded key into the
snapshot. Transfer the temporary name's reservation instead of allocating a second name.
A known length for a variable-width key does not authorize reading its associated value.

For Uint8 views synthesize enumerable indices from fixed validated view metadata, with no
page reads during selection. Preflight the number of such keys and generate their decimal
names only after checking each name's width, storage and debit.
Reuse the integer-indexed filter for shadow records. Observe proper virtual enumerability
for other admitted exotics. Skip virtual nonenumerable length.
Resolve native descriptors by manifest identity. Sort canonical array indices numerically
before other String keys in creation order. Carry one ordinal entry per scanned slot to
check duplicate ordinals, even when the name is filtered.
Use bottom-up merge passes over fixed-width ordinal or ordering records.
At pass widths 1, 2, 4 and so on, debit one per entry before merging the pass;
merge compares numeric order and moves owned descriptors, without reading or copying names.
Retain one paid scratch entry per item for the passes. Reserve result keys before
the snapshot becomes live. Keep the current key and reservation live through Get,
callbacks, child traversal and member-name output or omission. Release the snapshot
entry only when that entire visit completes. Reserve temporary decimal keys at their visits.
After selection, Get values
through the actual receiver, so later mutations can change values and descriptor kinds
but cannot extend the selection.

## Traversal and output

Use a flat explicit stack with one frame per open container. Each frame has an identity,
a cursor, a retained snapshot or borrowed replacer list or captured Array length, and an
output chain. Before opening a frame compare the candidate's canonical object identity
with active ancestors from newest to oldest and throw on the first match.
Represent heap objects by ObjectId and admitted manifest objects by their canonical
intrinsic IDs. Never compare pointer addresses or mark all previously visited objects.
Capture Array length once after opening the frame. Arrays visit every index,
including holes and inherited members. Non-Arrays with a property list visit that list
as supplied, including inherited or nonenumerable names.
After completing a child, omit undefined in an object and emit null in an Array.
An undefined root returns the VM undefined value.

Use append-only UTF-16 output segments with movable head and tail indices.
Detach the child chain until its serialization finishes.
At that time an object child with a result gets its comma when needed,
line feed and indentation when pretty printing, quoted member name, a one-unit colon
segment, and a separate one-unit space segment only when the gap is nonempty. Then splice
the child chain. A missing result produces none of that
prefix, regardless of key size. Arrays place their separator and indentation after child
completion and splice the child or insert null.
Charge the open delimiter after container entry and snapshot or length capture.
At close, add the line feed and parent indentation for a nonempty pretty-printed container,
then add the close delimiter. Empty containers emit just their two delimiters.
Emit indentation from the inline gap and depth, in source order and bounded pieces.
Check additions against one result quota for all detached and attached chains.
No child text is copied to a parent and no insertion shifts prior output.
Use flat segment indices with an iterative walk and teardown. The segment count never
exceeds the emitted unit count, since segments carry at least one unit.
Finally reserve an exact-size UTF-16 destination and copy the chain in output order.
Move the destination into the existing `Value::String(Vec<u16>)`; drop the chain
and release its reservation without adding a second unmetered variable copy.
The ordinary caller's result path then uses the inherited Value encoding or operand rules.

Quote strings from UTF-16 slices, in successive groups of up to 64 code units.
Debit `U(group_units)` for the group's read before inspecting it. A high surrogate at a group boundary
defers classification until the next group's first unit is charged; no pre-read occurs.
If the high surrogate is the last input unit, emit its lone-surrogate escape in the final
group without another input-read debit.
Emit quotes, reverse solidus and the five standard short control escapes as prescribed.
Use lower-case four-digit escapes for other controls and lone surrogates.
Emit a valid pair as its raw two units. Copy other units verbatim, including U+2028/U+2029.
Perform escaped expansion in fixed scratch holding at most 390 UTF-16 units for each group, including a deferred unit.
Reserve its 780 bytes once before beginning a quote and release after the last quote
segment is emitted. Check result quota and charge before allocating or copying each resulting piece.

## Logical fuel

The following debits supplement inherited dispatch, guest instructions, point/edge,
String/BigInt payload, call, conversion, definition and result publication debits.
A named event debit replaces the generic copy tariff for the same physical copy.
A distinct copy of the same payload gets its own event or generic tariff. A logical
call-operand debit and an inherited debit still apply when their width also determines
a JSON copy tariff. Detected metadata corruption follows the existing corruption path.
For operations factored from code without an inherited hook, use the debit below.
Here `U(n) = ceil(n / 64)` for code units and `B(n) = ceil(n / 128)` for bytes.
Zero-length width terms cost zero. Fixed entry terms still apply.
Use the listed order within each event, after checking the applicable reservation.

| Event | Debit before the event |
| --- | --- |
| Activation, accepted slot classification, conversion, or call | 1 per activation; 1 per object brand examination (before fixed metadata); 1 per JSON-requested abstract conversion, including a ToLength and space integer conversion, before dispatching it; 1 per JSON-requested Call before entering the normal call path. A callable test costs 1 before the inherited lookup. |
| Setup and root | 1 before allocating the ordinary holder, then 1 before defining its root data property; `U(n)` for copying the gap into inline storage. A copied root String/BigInt is reserved before the definition or encoding. |
| Visit | 1 per root, Array index, selected object member or replacer Array index, even for a missing value or omitted result; for a synthesized decimal index add `U(digits)` before generating it. |
| Bounded Get/GetV | 1 before each own probe, including inherited levels, after `U(key_units)` for using a variable String key each time; charge the inherited one per prototype edge before following it. For a heap String lookup outside the integer-indexed view path, reserve and debit `B(9 + 2 * key_units)` for canonical lookup-key preparation. Before packed transfer add `B(record_bytes)`, in addition to inherited payload charges, and before a second JSON-owned copy add its width debit. Fixed prototype-loop comparisons are covered by the per-probe debit and existing prototype depth cap. A virtual byte read has the same probe charge, with no physical page-dependent charge. |
| Temporary read/write or copy | For copies without a named tariff, `U(n)` per JSON-owned UTF-16 copy and `B(n)` per JSON-owned encoded byte copy. Before moving an already created callback result into native state, debit 1 for the handoff, with no new payload-copy debit. Before a JSON-invoked guest call that uses a variable receiver or arguments, additionally debit `U(n)` for each String and `B(n)` for each BigInt logical call operand. Retain the caller's existing payload debits. |
| Coercion scratch | `U(input_units)` before String-to-Number encoding and scanning, besides the inherited conversion debit. BigInt decimal pays its inherited limb import, per-iteration division and chunk, and output charges. Number decimal pays the conversion entry before formatting into 128 logical scratch bytes when ToString needs a temporary String. Reserve and debit the exact UTF-16 spelling before allocating and copying it, including fixed primitive literals. |
| Container | 1 per ancestor identity comparison and 1 each for frame push and pop. Take 1 before beginning fixed key-shape/index metadata, and 1 before each stored slot probe. After preflighting a slot's widths, debit `B(slot_bytes)` for payload transfer, `U(name_units)` for decoding and classifying a String suffix, and `B(bytes)` for each derived persisted point-key copy before its read. Take 1 for each reverse-index or Enumerable probe and 1 to retain each key or ordinal entry; add `U(digits)` before synthesizing a virtual key. Debit both merge sorts by their entry count each pass. |
| Replacer deduplication | 1 for each accepted candidate, including duplicates. Debit `U(n)` before hashing its units and 1 per bucket probe; for equal hash and width debit `U(n)` before comparing units. Debit 1 per newly retained entry. Use stable open addressing with the recurrence below and charge setup or growth before allocating the new buckets. |
| Output | 1 per nonempty segment plus `U(n)` for its `n` emitted units, and 1 per splice of a nonempty completed child chain. Fixed tokens each form one segment, and quote expansion uses a segment per nonempty input group; the enclosing quote units each form their own segment. Gap output is split into groups of up to 64 units. Allocate the exact result with 1 plus `U(total_units)` before flattening. |

A counted dedup table starts empty. Upon first insertion allocate eight buckets.
Use 64-bit FNV-1a over the high byte then low byte of each UTF-16 unit, with initial
value 14695981039346656037 and multiplier 1099511628211 modulo 2^64.
Probe from the low bits of the hash, increasing modulo capacity. Confirm equality using
raw units, never hashes alone.
An empty table establishes absence without a probe. Otherwise find equality or the first
vacant bucket before testing occupancy. For an absent entry, check local and aggregate key
count and code units before reserving storage or debiting work to grow the table.
For an absent entry that would exceed half occupancy, double the table, reserving old
and new storage together. Before allocating debit one per new bucket;
rehash cached hashes in list insertion order and debit one per probe.
After allocation or growth, probe the resulting table for the new entry. Without a
capacity change, reuse the previously found vacant bucket.
Keep the list as the source of serialized key order.
Release the table after setup and leave only the immutable key list.

## Qualification gates

Add a trace oracle with an independent schedule calculator and targeted one-short
tests at a key slot pre-copy check, packed long value probe, callback argument copy,
callback-result admission, delayed member-name quotation, byte-view read and final String copy.
Check quota exhaustion independently from fuel exhaustion.
Use one-short storage and fuel for fixed primitive and Number ToString copies.
Check the live hint reservation during reentrant coercion and exhaust each aggregate
key limit immediately before a fifth unique replacer candidate would grow the table.
A getter and replacer that omit a long name must still run when output room fits only
the empty object delimiters. A child throwing a sentinel must beat any delayed name work.
Use test-only configured budgets to isolate both checks.
Include actual limits at 256 isolated frames, 32 nested JSON entries and with otherwise
allowed entries that exhaust the aggregate live bytes. Test catch-and-reenter after an
ordinary throw, aliases, active ancestor cycles, a key-list Get that changes its later
entries, and arrays with prototype indices and large captured lengths.
Probe exact code units for a split ten-unit gap, lone surrogate keys and values, and
a valid pair crossing the quote scan group boundary. Independently count the colon
and pretty-printing space segments, a trailing high surrogate at a group boundary,
and refusal when fewer than 780 scratch bytes are available. Reenter during a getter
and nested child hook to show the current key is still charged, then check both omitted
and emitted parent members. During reviver write-back, replace a long old value with a
Boolean and check that the old record is never copied.
Exercise both a staging-allowance refusal and a permitted update with the same old record.
Check a deletion that would relocate a long dense key when only a small remaining
allowance is available.
With only the root visit and container contribution held equal,
compact empty-object output pays four fuel for its two token
segments and two fuel for final allocation and flattening.

Repeat representative sufficient and one-short deliveries on the hot overlay and after
reopening the last committed frontier in a fresh process.
Compare logical debits, callback order, error/result, heap identity, pending jobs,
delivery frontier and outbound records. Instrument bounded storage to confirm the
variable body was never copied on a failed pre-copy check and that virtual selection
reads no backing pages. Record canonical references and UTF-16 results through normal
checkpoint publication and transfer. Preserve the profile 60 baseline and pinned
original Test262 outcomes in the qualification record.
