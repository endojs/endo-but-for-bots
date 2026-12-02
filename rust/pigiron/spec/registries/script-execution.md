---
id: script-execution
kind: registry
affects: [LANG-BINDINGS-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, LANG-MAP-1, LANG-BINARY-1, METER-SCHEDULE-1, TURN-QUIESCENCE-1, TURN-EFFECT-1]
---

# Persistent Script execution slice

The execution slice uses the [Script instruction registry](script-instructions.md).
Its fuel schedule is `pigiron-script-work-1`.
The constant Script executable retains the schedule in the [literal registry](fuel.md).

The host creates compartments and supplies byte-out endowments before opening a delivery.
The host entry resolves an installed source grant in the target compartment.
Unknown compartments and missing source grants reject before creating a delivery overlay.
Compartments have independent global objects and persistent global lexical cells.
Each Script starts with declaration instantiation. A global lexical cell is distinct
from a same-named ordinary global object property. A declaration conflict prevents
installation of the entire declaration table. An uninitialized cell cannot be read
or assigned, and an initialized immutable cell cannot be assigned again.
Top-level `this` retains the compartment's intrinsic global object identity.
`globalThis` initially names that object through a global property.
`Infinity`, `NaN` and `undefined` are immutable own globals.

The slice supports ordinary own data properties, array index and length access, and
extension of array length. It provides Map construction from null, undefined or an
array of entry objects. Map methods are receiver-checked and use the heap's
SameValueZero point keys. The methods are shared fixed native identities.
Typed array operations cover construction from a length, array or view, indexed
reads and writes, and shared views from `subarray`. A `buffer` read preserves the
identity of the underlying byte storage.
The [fixed binary view registry](script-binary-views.md) records the later profile 6 constructors.
Ordinary strict functions capture lexical cells by reference, hold the home compartment
for name resolution, and receive the call site's receiver.
Reopening the store keeps a closure's function identity, captured cell identities,
and artifact-local function index.
Each invocation receives distinct parameter cells and an unmapped arguments object.

Primitive conversions and ordinary object coercion hooks execute synchronously with
the same frame and fuel rules as other calls. Ordinary objects use the shared native
`valueOf` and `toString` when they have no own property of the corresponding name.
Coercion calls the hooks in the order selected by the conversion hint.
Default coercions specific to Array, Uint8Array, and Function are outside the slice.
Full prototype graphs, descriptors, shrinking arrays, general iterators and native
jobs belong to later slices.

## Meter and quotas

| Phase | Work credits |
| --- | --- |
| Instruction | One before every instruction's semantics. |
| Declaration instantiation | One per declaration before testing or staging the table. |
| Native call or construction | One after recognizing the callable and before its native semantics. |
| Local name resolution | One per nonempty lexical scope searched. |
| Function declaration | One per script-level declaration before installing the declaration table. |
| Closure creation | One per captured scope before allocating and saving the closure. |
| Strict function call | One per call, captured scope, parameter, and supplied argument. |
| Map entry initialization from an array | One per entry before reading and inserting it. |
| Uint8Array element initialization from an array | One per element, debited for the array before collecting its values. |
| String constants, property key conversion and definition, string-to-Number, concatenation, comparisons, and Map key processing | One per started group of 64 UTF-16 code units processed at each phase. String comparison uses the shorter operand length. |
| Byte buffer initialization or copy and output copy | One per started group of 64 bytes before writing or copying. |

A debit that exceeds the remaining balance leaves the accounting unchanged.
The operand stack in each frame is capped at 1,024 values.
A delivery has a maximum active depth of 64 function calls and one outer Script frame.
A closure can capture a maximum of 256 nonempty lexical scopes. A string and a typed array backing
allocation each have a maximum length of 65,536 code units or bytes, respectively.
A typed array initializer can collect at most 1,048,576 UTF-16 code units across
its string elements before conversion.
One delivery can stage at most 1,024 output records and 65,536 output payload bytes.
The output limits apply across all byte-out endowments used during that delivery.
Limit or fuel exhaustion discards the delivery overlay and its outbound records.
Logical work is independent of the physical StoreGroup adapter.

## Checkpoint boundary

The VM starts a delivery overlay and executes one synchronous Script job.
Normal and abrupt JavaScript completion both end the job. At quiescence the VM
finishes the delivery overlay; the consumer still controls checkpoint publication.
Fuel and resource failures discard only the failed input's overlay, preserving
earlier staged deliveries and allowing the failed input to be retried.
A storage or engine error ends the group through the host's failure path.
No guest completion value or raw heap reference crosses the delivery API.
The sole syscall primitive copies a single Uint8Array view into an ordered staged
output tagged by its endowment. Each endowment has a distinct persistent function
identity even when tags coincide. The copy retains its bytes even when a subsequent
guest write aliases the view's backing buffer.


## Store records

The root namespace holds the big-endian compartment ID to eight-byte global object ID
mapping under the prefix `script-global/`.
The companion prefix `script-global-identity/` precedes the eight-byte global object ID
and marks its restricted global properties with the one-byte value 1.
Execution namespace keys begin with `script-lexical/` for global lexical cells,
`script-scope/` for local lexical cells, `script-function-name/` for restricted
Script function declarations, or `script-closure/` for retained functions.
The lexical, scope, and declaration keys append their eight-byte compartment or
scope ID followed by the UTF-8 identifier.
A cell value begins with one flags byte. Bit 0 marks mutability and bit 1 marks
initialization. An initialized cell appends the encoded heap value.
Function name markers have the one-byte value 1.
Closure keys append the eight-byte function object ID.
A closure value packs the 32-byte code content address, the four-byte function index,
the eight-byte home compartment ID, the eight-byte home global object ID, and zero
or more eight-byte capture scope IDs from outermost to innermost.
The code address resolves to canonical verified instructions on a cold call.
These records share the heap's delivery overlay and become durable together.
