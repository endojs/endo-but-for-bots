---
id: script-regexp
kind: registry
target: rust
depends: [regexp-profile, regexp-frontend, regexp-matcher, regexp-case-data, script-assignment-patterns-tuple, intrinsic-manifest-v18, heap-point-records, native-reclamation-roots, fuel]
affects: [REPROFILE-LITERAL-1, REPROFILE-OBJECT-1, REPROFILE-STATE-1, REPROFILE-WIRE-1, REPROFILE-REALM-1, REPROFILE-QUAL-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, WAKE-HIT-1, WAKE-ACCOUNTING-1]
---

# Native Script RegExp development ABI

The Rust engine implements profile 43 for explicit development use.
The native adapter continues to execute retained profile 42 artifacts and checkpoints.
The [roadmap](../decisions/regexp-profile-roadmap.md) defines subsequent pattern
and protocol work and tracks the open interior-surrogate result projection.

| Field | Value |
| --- | --- |
| Script profile | 43 (RegExp43) |
| Header after `PIGIRON\0` | `02 00 2b 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Checkpoint | `43` |
| Script work schedule | `pigiron-script-work-43` |
| Manifest | `locked-realm-bootstrap-v18` |
| Consumer invocation extension checkpoint | `43+consumer-invoke-1` |
| Consumer invocation extension work schedule | `pigiron-script-work-43+consumer-invoke-1` |

Preserve inherited artifact envelope, source and artifact digests, function framing,
ordinary reference forms, completion, and authority rules.
The [consumer invocation extension](consumer-message-delivery.md) retains the
inherited qualifier and pin codec, including its base-profile check and exact
enrollment selection. It uses the new base Script schedule for Script work
and the extended schedule for invocation work.
Scope the new encodings to 43 and explicit inheritors.
Profile 42's instruction table ends at `8b`.
The metadata byte `20` belongs to async-generator handlers.
The separate namespaces below introduce no new Value tags, resume phases or flags
in the function header.

## Literal and Code

The parser selects the slash lexical goal at each token boundary, including ASI and
restricted productions, and supplies the exact UTF-16 suffix to REFRONT-GOAL-1.
Carry the scanner's body and flags as exact separate slices through trusted compilation,
including escapes, flag order and any raw supplementary characters.
Scan, admit and compile every syntactically reached literal during ingestion, including
dead statements and dormant function or class bodies.
Invalid lexical tokens, flags and proven invalid patterns are Script syntax errors.
The scanner stops before a backslash in the flags position.
At that exact Script token boundary, reject an adjacent Unicode escape denoting
an IdentifierPartChar as a forbidden flag escape.
An escape separated by trivia belongs to subsequent Script syntax.
Deferred and unchecked patterns are unsupported source. Preserve that distinction even
when an unchecked introducer prevents a conclusion about the rest of the pattern.
Source, verifier and compile limits are administrative admission failures.

Allocate opcode `8c`, `RegExpLiteral`. Its inline fields are

```text
8c | bodyUnitCount:u32le | flagsUnitCount:u8 | body:u16le[bodyUnitCount]
   | flags:u16le[flagsUnitCount]
```

The body has at least one unit. The flag slice has at most eight units before admission.
Both are bounded by the frontend, and the body is also bounded by the Script string
limit of 65,536 units. Check all counts and multiplication before copying.
The inherited 1 MiB artifact, 65,536 aggregate opcode and 8,192 constant limits apply.
A literal contributes one opcode to the aggregate. Its immediate bytes consume artifact
capacity and are outside the constant table.
Every decoder verifies the entire immediate in every function. Run the frontend's
scanner in RegExp goal on the exact synthetic token `/` + body + `/` + flags.
Require the returned spans and token end to coincide with those delimiters and slices.
Then run frontend admission, project the admitted terms once through
`Admitted::terms` with the same frontend meter, and pass the projected terms and
options to matcher::compile. Apply this order in source ingestion and Code
verification, keeping Admitted alive through compile.
A zero body, scan or admission failure, impossible result, truncated or overlong
immediate rejects Code before it can dispatch, even in unreachable instructions.
Use WireError::Format for invalid syntax, mismatched spans or truncation,
WireError::Bounds for wire or verification limits, and WireError::Incompatible
for unsupported patterns and incompatible tuple selection.
Every byte within these fields is an immediate byte and an illegal branch, handler
or resumption target. Preserve function-relative instruction boundaries.
The verifier gives the instruction a normal edge with one ordinary Value pushed,
no operand consumed, and no scope, protected owner, pending completion, or frame-role
change. Apply ordinary stack and fallthrough proofs. There is no private resume edge.

For `/a/ig`, the complete instruction is `8c 01 00 00 00 02 61 00 69 00 67 00`.
Changing the second flag unit to `69 00` rejects the instruction even where dead.
Changing the body unit to `0a 00` rejects it as a literal even though the dynamic
constructor admits that raw one-unit pattern.

During dispatch use the verified immediate after its successful ingestion compile.
Create a fresh extensible RegExp every time. Install the shared RegExp prototype,
the original body and flags, and the initial ordinary own lastIndex.
Define lastIndex with the same attributes as construction and finish with the
ordinary strict Set to positive zero.
The literal does no global RegExp lookup, constructor call or runtime source parse.
Equal literals and repeated executions of the same site never share a guest instance.

## Proposed manifest delta

Lift all v17 IDs and descriptors, relative key and recipe order, symbols, prototype
edges, role codes, globals and protected names.
Append one initial global recipe named `RegExp`, value the canonical constructor,
with the inherited protected-constructor global attributes, all false.
Add that exact protected UTF-16 name. `match`, `species` and `toStringTag` use the
existing well-known symbol IDs.
The 16 new objects are nonextensible. All their listed data properties are nonwritable,
nonenumerable and nonconfigurable. Every listed accessor is nonenumerable and
nonconfigurable, with an absent setter. Each callable's own keys start with
`length`, then `name`. All new callables have Function.prototype as prototype.
Only `RegExp` is constructible. Its own `length` is 2 and its name is `RegExp`;
after those keys it has `prototype` pointing to `RegExp.prototype`, then
Symbol.species with get identity `RegExp.get [@@species]`. The getter has length
0 and name `get [Symbol.species]`, and returns its receiver unchanged.

`RegExp.prototype` is ordinary, unbranded and has Object.prototype as prototype.
Its ordered own keys are exactly the following table's order, following the pinned
RegExp prototype sections for the admitted subset. The constructor property is
a data edge to `RegExp`. The other data edges are to the three methods. Each
accessor uses the indicated native getter.

| Key | Kind | Canonical identity | Callable length and name |
| --- | --- | --- | --- |
| constructor | Data | `RegExp` | Inherited from its constructor row above |
| exec | Data | `RegExp.prototype.exec` | 1, `exec` |
| dotAll | Accessor | `RegExp.prototype.get dotAll` | 0, `get dotAll` |
| flags | Accessor | `RegExp.prototype.get flags` | 0, `get flags` |
| global | Accessor | `RegExp.prototype.get global` | 0, `get global` |
| hasIndices | Accessor | `RegExp.prototype.get hasIndices` | 0, `get hasIndices` |
| ignoreCase | Accessor | `RegExp.prototype.get ignoreCase` | 0, `get ignoreCase` |
| multiline | Accessor | `RegExp.prototype.get multiline` | 0, `get multiline` |
| source | Accessor | `RegExp.prototype.get source` | 0, `get source` |
| sticky | Accessor | `RegExp.prototype.get sticky` | 0, `get sticky` |
| test | Data | `RegExp.prototype.test` | 1, `test` |
| toString | Data | `RegExp.prototype.toString` | 0, `toString` |
| unicode | Accessor | `RegExp.prototype.get unicode` | 0, `get unicode` |
| unicodeSets | Accessor | `RegExp.prototype.get unicodeSets` | 0, `get unicodeSets` |

The manifest identities are exact UTF-8 spellings with the inherited byte-sorted
enumeration and v17 lift/projection. Assign native call roles, no scalar slots
and no new compact selectors. Resolve and freeze the cyclic constructor/prototype
graph by the inherited locking policy. The proposal supplies no RegExp
Symbol.match, Symbol.matchAll, Symbol.replace, Symbol.search or Symbol.split
method, iterator or RegExp.escape implementation.
`Symbol.match` still participates in IsRegExp through ordinary property access.
The `unicodeSets` getter and generic flags getter expose their public algorithms
within this profile's pattern subset. The [protocol](../nodes/regexp-protocols.md)
and [pattern](../nodes/regexp-pattern-extensions.md) nodes retain their release obligations.
The [v18 manifest](../nodes/intrinsic-manifest-v18.md) defines identity, shape,
descriptor and query requirements. Native guest integration must qualify realm bootstrap.

## Construction and public methods

Use the pinned [RegExp construction](../upstream/ecma262-regexp-construction.md)
and [matching](../upstream/ecma262-regexp-execution.md) algorithms.
Use ordinary Get, Set and coercion, including exact abrupt completion propagation.
For ToString of an object, use ToPrimitive with string hint, honoring
Symbol.toPrimitive, toString and valueOf in the inherited order.
ToString of a Symbol throws TypeError.

1. Compute IsRegExp of pattern. A primitive is false. For an object, Get
   Symbol.match once. A value other than undefined determines the answer by
   ToBoolean. An undefined result falls back to the actual RegExp brand.
2. On call use the active constructor as the effective newTarget. If IsRegExp
   was true and flags is undefined, Get pattern.constructor once and return
   pattern on SameValue. On construct use the actual newTarget and skip the
   early return. Bound construction retains the inherited target substitution,
   and class super and Reflect.construct supply their inherited newTarget.
3. When pattern is branded, use original source, and for undefined flags use its
   original flags. This branch depends on the internal brand even after an
   IsRegExp false. Otherwise if IsRegExp was true, Get source, then Get flags
   only if the explicit flags argument is undefined. Otherwise take pattern
   and the explicit flags unchanged.
4. Resolve Get(newTarget, "prototype") with the original receiver. Use the
   result if an object, otherwise use the newTarget realm's RegExp.prototype.
   The authenticated compartments share the same frozen table. Reserve the
   fresh object here, initially with ordinary lastIndex undefined (writable,
   nonenumerable, nonconfigurable). Keep any partially initialized state
   private and unreachable. A caught conversion or syntax error can leave
   prior guest effects, including effects of reentrancy. Clean the unsuccessful
   private allocation without rewinding nested allocations.
5. Convert P then F independently. Each undefined becomes the empty String.
   Check native String limits, then admit, project terms, and compile in the
   same order as for source ingestion, omitting the literal scanner.
   Flags and Pattern errors become SyntaxError. Deferred and Unchecked use the
   existing host unsupported-profile outcome (`Stop::Abrupt(GuestError::Unsupported)`):
   bypass guest catches, cleanup and promise rejection and discard the delivery.
   In particular this path makes no syntax claim for an unchecked pattern.
   On success initialize the immutable source and flags and perform the ordinary
   strict Set of lastIndex to positive zero before returning the RegExp.

The actual brand survives a change of prototype or integrity level.
The default Object.prototype.toString brand is RegExp for a branded instance,
subject to the inherited Symbol.toStringTag override. The canonical prototype
has no RegExp brand. Each individual flag getter requires an object and reads
the corresponding original flag bit for a branded receiver. It returns
undefined for the canonical prototype and throws TypeError for other unbranded
receivers. A branded instance's unicodeSets is false. The source getter uses
the same object check and prototype exception, returning `(?:)` for the canonical
prototype, and the escaping below for branded receivers.

For source, preserve original UTF-16 spelling except as follows.
Return `(?:)` for the empty pattern. Traverse backslash escape pairs and bracket
state from left to right. Retain existing escape pairs except a backslash followed
by a raw line terminator, for which replace the entire pair as below.
Escape unescaped slash outside a class as `\/`; slash inside a class remains raw.
Replace raw LF, CR, U+2028 and U+2029 with `\n`, `\r`, `\u2028` and `\u2029`,
respectively. Apply these substitutions also to the escaped line terminator
case, dropping the prior backslash. Leave lone surrogates and all other units
unchanged. This deterministic EscapeRegExpPattern spelling preserves an admitted
pattern and makes its slash-delimited form lexically usable.

The generic flags getter requires an object and Gets hasIndices, global,
ignoreCase, multiline, dotAll, unicode, unicodeSets and sticky, in that order.
Apply ToBoolean to each captured Value and append the matching ASCII letter
from `dgimsuvy` for every truthy value. The generic toString first requires an
object, then Gets and applies ToString to source and then to flags, in that
order. Concatenate slash, the resulting source, slash, and the resulting flags.
Both generic methods observe getters and inherited or own shadowing.

## Exec, test and result

Native exec checks its actual receiver brand before ToString of its argument.
A missing argument converts to the string `undefined`. Test first requires
an object, applies ToString to its argument, and then calls RegExpExec.
RegExpExec performs ordinary Get of exec exactly once. If callable, call
the obtained value with the original
receiver and the converted String. Accept an object (including callable or
Promise) or null, and throw TypeError for all other results. Otherwise require
the actual RegExp brand and use built-in exec with that already converted
string. Test returns whether the result is other than null.

Built-in exec Gets lastIndex once and applies ToLength even when neither g
nor y is set. ToLength uses number-hint ToPrimitive, ToNumber, truncation
toward zero, and clamping to the inclusive range 0 through 2^53−1.
Compare the exact nonnegative integer against UTF-16 length before narrowing
an index. Without g and y the local start is zero and exec never Sets
lastIndex. With either flag, a start beyond length or an exhausted search
strictly Sets positive zero and returns null. With y, attempt at the
requested character only, even with g also present. Without y, attempt
successive probe positions through the terminal boundary on failure, using
AdvanceStringIndex in the active mode. Prepare the matcher input using the
pinned Unicode 16 provider and UTF-16 modes. Map valid probe coordinates
to the prepared character, including the terminal boundary as an eligible
attempt. In Unit mode the mapping is the identity. For the initial Unicode
probe, binary-search for the greatest prepared boundary with unit offset
at most the requested offset. This takes at most 17 boundary inspections for
the Script String limit, without scanning a prefix. A Unicode probe inside a
surrogate pair is a probe into the containing character. After a failed
nonsticky attempt below the terminal boundary, increment the character cursor
by one and set the probe to that next boundary's unit offset. From a
character boundary this is AdvanceStringIndex; from the low surrogate of a
pair it advances one unit and reaches the same next boundary. A failed
nonsticky attempt at the terminal boundary exhausts the search. The [roadmap](../decisions/regexp-profile-roadmap.md)
leaves its successful result projection open. Preserve the distinct guest
probe and match boundary coordinates until that decision.

On success with g or y, strictly Set lastIndex to the projected end before
creating the result. Do the write even when the value is unchanged. An ordinary
failed write, including a frozen lastIndex, throws TypeError. Use no automatic
advancement after a zero-length success in exec or test.
Every other success uses exact boundary offsets in UTF-16, with no lossy
string round trip. Create an Array with length capture count plus one and the
intrinsic Array prototype of the active realm. Define own data properties in
specification order, index then input then zero then groups then capture
indices 1 through n. Each data property is writable, enumerable and configurable.
Input holds the converted string; index is the projected match start.
Element zero holds the full substring. Matched captures hold their substrings,
including empty strings. Every unmatched capture has an own undefined element.
Groups is an own undefined property because named groups are outside this subset.
With d, build an ordinary fresh Array of the same length containing fresh
two-element Arrays [start, end] for the full match and every participating
capture, and explicit undefined for the others. Define its own groups property
as undefined and then define the outer array's own indices property.
The inherited Array length descriptor and index ordering apply to all arrays.
Use ordinary own-property creation, independent of inherited setters, species,
constructor and public flags.

## Typed heap state and retention

Use unsigned big-endian fields for the new Heap points. Let id be a nonzero
u64 identity within the allocation frontier. The key is an exact prefix
concatenated with id, and bytes after the specified fields are invalid.

| Heap key | Record |
| --- | --- |
| `01 || id` | One byte `21`, native RegExp brand |
| ASCII `script-regexp/` followed by id | One byte `01`, bodyUnitCount:u32be, flagsCount:u8, flags ASCII bytes in original order |
| ASCII `script-regexp-source/` followed by id | Exactly bodyUnitCount UTF-16BE units, including an empty record for empty source |

The flags record is at most 14 bytes including its version byte. Validate version,
lengths, flags and owner before using the record to read the source. Only admitted
flags are legal, with no duplicate, u/v combination or v. Flag order is preserved
and is not constrained to sorted order. The source is bounded at 131,072 bytes.
Validate matching source length before use. No valid state exists without both
companions. A typed import must validate all RegExp owners, point framing, descriptors,
and companions and reject missing, orphaned, or incorrectly owned state.
For each original source and flags pair, admit the source, project the terms, and
compile in that order before the image becomes authoritative.
Validation consumes host verification work. Corruption follows the inherited
store failure path. No guest hook can replace validation.

A native checkpoint may carry storage-managed validation metadata maintained in
the transaction that publishes its points. Verify the affected owners before
publication, including any new or altered source/flags pair, and verify the shape
and ownership of changed lastIndex and property index records. Check a changed
allocation frontier for canonical encoding and monotonicity.
Rollback must discard the corresponding validation worklist.
An ordinary lastIndex assignment on a previously validated owner does not require
revalidating its unchanged source.

Reopen a trusted native checkpoint by checking the validation metadata in the
same snapshot as its head. This check must have bounded work independent of total
objects and total RegExp instances. Preserve cold wake accounting from before open
through publication. An out-of-band edit to a protected point must invalidate the
recorded validation and fail closed before using the checkpoint. A native store
may reject checkpoint files whose validation metadata is missing or inconsistent.
Restoration during execution still validates and reconstructs each instance it uses
under the prescribed work schedule.

For id 1 and original source `a` with flags `ig`, the three key/value pairs in
table order are

```text
01 0000000000000001                                  -> 21
7363726970742d7265676578702f 0000000000000001         -> 01 00000001 02 69 67
7363726970742d7265676578702d736f757263652f 0000000000000001 -> 00 61
```

The ordinary own descriptor for lastIndex uses the inherited string-key point
`02 || id || UTF16BE("lastIndex")` and the normal order and enumerability points.
Its initial record is `0a 01 04 0000000000000000`. Freezing changes only the
ordinary writable flag to zero. The stored value can be any canonical Value,
including an object, callable, Symbol or Negative Zero. It must remain a data
descriptor with enumerable and configurable false. A missing descriptor or any
other shape on a published RegExp is corrupt. Use ordinary inherited storage
for prototypes, integrity, property order and user-defined descriptors.
Use the canonical manifest reference encoding (`07 11` and exact ID bytes)
for saved intrinsic methods and accessors.
Stage the successful brand, companions and property state under the inherited
allocation and delivery publication boundary.

The state and source records are owned companions with no outgoing Value
edges, and no object owns Code merely because it originated from a literal.
Follow ordinary descriptor edges, notably objects and Symbols saved in
lastIndex, and explicit prototype edges. Keep verified literal instructions
through the existing grant, Code and closure retention rules.
No program pointer, compiled matcher, match input, capture scratch, host
address or cache entry is persisted. Restart recovers the matcher from the
original fields, and preserves aliases to the same instance, method identity,
lastIndex attributes and value, and dormant source-bearing Code.
Admission, grants, dispatch, checkpoint open, publication and typed transfer
must all agree on the tuple. Readers through 42 reject 43. A successor retains
earlier lineages under their exact original headers, checkpoint formats,
schedules and manifests. No mixed tuple or relabeling is valid.

## Work and qualification

Carry forward inherited dispatch, property, coercion, call, strict Set, frame,
allocation and ordinary descriptor schedules. The deltas below are additive
only where explicitly listed. A mechanical cache may share work only while
preserving the same debits and first failure at each fuel boundary.

- **Ingress and restoration.** Slash tokenization, pattern admission, matcher
  compilation, Code verification and durable validation use independently
  bounded trusted work under the inherited artifact and checkpoint contracts.
  Use 16,777,216 leaf events per artifact verification shared across all its
  scanner, admission, term-projection and matcher-compile calls. Use the same ceiling for the
  compiler ingestion pass over a Script source, and per state/source pair when
  validating a checkpoint or import. Count each action in the documented leaf
  event order. The next event after that ceiling is an administrative resource
  failure. These counters never debit a guest delivery. Preserve inherited
  verified Code load charges for runtime artifact access.
- **Metadata and allocation.** Charge one before a native RegExp state header
  read. Before reading the source point charge ceil(bodyUnitCount / 64).
  Before creating a fresh RegExp charge one for its allocation in addition to
  any inherited prototype-selection debit. After successful compile (or for
  an already verified literal), before staging its immutable companions
  charge one plus ceil((bodyUnitCount + flagsCount) / 64).
  Inherit ordinary lastIndex descriptor and property operation work.
  No frontend or matcher event is charged during execution of the literal.
- **Dynamic frontend and matching.** Debit one from the same guest delivery
  budget for every REFRONT or REMATCH event before its action. Constructor
  admission follows conversion, then term projection pays Project once per
  term and matcher compilation follows.
  Exec rereads the immutable state after ToLength, repeats admission, projection
  and compile in that order, prepares input, then attempts the in-range probes
  in the stated order. Pay the same reconstruction work every time, including
  after reopen. Charge no separate probe mapping or AdvanceStringIndex event.
  The initial mapping uses the bounded lookup above and subsequent probes use
  one next-boundary lookup. Start, failure and
  capture work follow the matcher event order. Search shortcuts that skip
  eligible attempts alter work and are forbidden.
  Map the leaf fuel stop to the inherited fuel route with the exact debited
  prefix. Map source, depth, program, input and scratch ceilings to host
  resource outcomes `regexp-source`, `regexp-depth`, `regexp-program`,
  `regexp-input` and `regexp-scratch`. Reservation failure uses
  `regexp-allocation`. Frontend or matcher invariant defects follow the
  inherited engine failure path.
- **Projection.** For source escaping debit one per traversed original unit
  before visiting it, and ceil(outputUnits / 64) before copying the known
  output width. Size calculation and copy use bounded work per unit; reject
  output above the 65,536-unit String ceiling as `string-code-units`.
  For toString concatenation use the inherited String ceiling and
  ceil(outputUnits / 64) before copying. Generic flags reads use inherited
  property charges and at most eight letter appends. For a successful native
  match debit one before creating each result Array, including indices and
  each pair. Debit one before defining each own data property of the
  result arrays, and ceil(sliceUnits / 64) before materializing each
  full or captured substring. Charge ceil(inputUnits / 64) before assigning
  the String to input. These are the result-builder allocation and property
  debits, with no second per-array or per-property charge for the same action.
  Ordinary index storage and descriptor encoding remain inherited.

The RegExp leaf work for `/a/ig` in each trusted literal verification pass
is 13 events: five Lex, two Flag, one Decode, one Consume, one Emit, one
Project, one ValidateTerm and one BuildTerm. A restored instance with the
same source and flags uses eight validation events, omitting the scanner.
Dynamic construction from `"a"` and `"ig"` takes those same eight events
from the delivery budget after coercion.

For the literal, creation contributes three RegExp-specific credits:
one for allocation and two for the companion staging. On native exec of that
instance against `"A"` at lastIndex zero, the RegExp-specific credits are 23: two
state reads, six frontend events (Flag, Flag, Decode, Consume, Emit, Project),
two matcher compile events (ValidateTerm, BuildTerm), one Prepare Decode,
five matching events (Start, Visit, Read, Compare, Accept), one result
allocation, four data properties and two String copies. These subtotals exclude inherited dispatch, property
access, String coercion, lastIndex Set and any separately metered Code load.

On fuel, resource or unsupported stop discard unpublished effects through
the inherited delivery path, including constructor hooks and any prior
lastIndex write in that delivery. Guest throws preserve inherited effects
and completion handling. Independent native qualification must include exact
and one-short budget witnesses, resource ceilings and rollback, malicious Code
and heap imports, bounded separate-process SQL reopen of branded instances and dormant
literal Code, callable/descriptor aliases, unchanged 42 replay, and classified
official cases for the exact admitted subset. The tuple is unqualified until
native integration, manifest qualification and the open result-projection
decision have all landed.
