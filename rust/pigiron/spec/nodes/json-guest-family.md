---
id: json-guest-family
kind: behaviour
target: rust
world: open
prefix: JSON
depends: [intrinsic-manifest-v28, object-descriptor-guest-family, bigint-guest-objects, fuel-balance]
sources: [upstream:ecma262-json-parse, upstream:ecma262-json-stringify]
---

# Guest JSON

## Contract

Admit the ordinary JSON namespace and its two synchronous functions from
ECMA-262 edition 16, sections 25.5 through 25.5.3.
The requirements apply to values already admitted by the selected PigIron profile.
The [meter](meter.md) and [turn](turn.md) contracts govern stops and replay.
See the [admission decision](../decisions/json-guest-admission.md) and
[qualification plan](../registries/json-guest-qualification.md).

## Requirements

- **JSON-INTRINSICS-1** Expose the same canonical ordinary JSON object through each
  authorized compartment's standard locked global recipe.
  Its prototype is the shared Object prototype.
  Its own keys are `parse`, `stringify`, and the canonical Symbol.toStringTag,
  in that order, with the tag value `"JSON"`.
  The methods are native callables with the shared Function prototype, own
  `length` and `name` properties in that order, and lengths 2 and 3 respectively.
  Apply the inherited lockdown descriptor and extensibility rules.
  The namespace has neither call nor construct behavior, and the methods lack
  construct behavior. The methods ignore their receiver.
  Do not take dependencies on an overridable global binding during either call.

- **JSON-PARSE-1** Apply ToString to the text argument once, using guest coercion.
  Validate the entire string as JSON before any reviver invocation.
  Accept the JSON grammar referenced by section 25.5, with the four permitted
  whitespace characters, quoted names, JSON escapes, and decimal numeric syntax.
  Reject invalid input with the canonical guest SyntaxError. Preserve the first
  abrupt completion, including one from coercion. Accept raw U+2028 and U+2029
  inside quoted strings as required by the JSON grammar.
  Decode strings and member names into exact UTF-16 code units, including lone
  surrogates. Use ECMAScript Number semantics, including correct binary64 rounding,
  signed zero, and overflow or underflow.
  Materialize fresh ordinary objects and Arrays with the standard prototypes.
  Create each member as a writable, enumerable, configurable own data property,
  even for `__proto__`. Duplicate decoded names keep their first creation
  position and take their last value. Arrays use dense own elements and their
  ordinary synthesized length. Apply the shared own-key order to results.
  The data grammar grants no compile, evaluation, lookup or host authority.

- **JSON-REVIVER-1** Return the parsed value directly for a non-callable reviver.
  For a callable reviver, wrap the value in the empty String property of a
  fresh ordinary holder with the standard Object prototype.
  On each visit Get the holder's current value once for that name.
  For an Object value capture its Array length or its enumerable own String
  keys, respectively, at entry to that object's descent. Visit Arrays by increasing
  decimal index and other objects in the captured key order. Each visit uses a
  fresh Get, including inherited values or accessors introduced during prior visits.
  Do not extend an existing snapshot in response to mutation.
  After each child visit, delete the original property for an undefined return,
  otherwise attempt CreateDataProperty with the return value. Ignore a false
  completion from either operation and propagate an abrupt completion.
  After processing those children call the reviver with the holder as `this`,
  and exactly the key and the original value captured for this visit.
  Return the root call result, including undefined. Objects newly reached through
  a current Get participate in traversal. Objects returned by the reviver are
  written back without an additional visit. Apply deterministic resource stops
  even to cycles introduced by reviver side effects.

- **JSON-STRINGIFY-SETUP-1** Select a callable replacer, or construct a shared list
  from an Array replacer before processing space or reading the root value.
  Snapshot the replacer Array length and Get each index in order.
  Keep String and Number primitives and objects with StringData or NumberData.
  ToString accepted Numbers and boxes using the standard conversions, and keep
  the first occurrence of each resulting String by code-unit equality.
  All other replacers leave the list absent. An empty list is present.
  Apply ToNumber to a space box with NumberData or ToString to one with StringData.
  For a numeric space use ToIntegerOrInfinity and clamp to zero through ten
  spaces. A String space contributes its first ten code units verbatim, even
  when this splits a surrogate pair. Other values give an empty gap.
  Then install the original value into the empty String own data property of
  a fresh ordinary holder with the standard Object prototype.

- **JSON-STRINGIFY-VALUE-1** Get each current property value using the actual
  holder as receiver. For Objects, including callables, and BigInt primitives,
  GetV `toJSON` and call it when callable, using the value as `this` and
  the String key as sole argument. Then call a callable replacer with the
  holder as `this` and the key and transformed value as its two arguments.
  Each property visit performs this hook sequence once, including when either
  hook returns a different object. Then apply the prescribed scalar box treatment.
  Use ToNumber and ToString for
  Number and String boxes, and extract Boolean and BigInt internal slot values.
  Symbol boxes keep ordinary object behavior. Propagate the first abrupt
  completion at every step. Serialize booleans and null as JSON literals and
  finite Numbers with the standard ECMAScript Number string conversion.
  Serialize non-finite Numbers as `null`. A remaining BigInt throws guest
  TypeError. Undefined, Symbols and remaining callables produce the
  undefined result of this property operation. At the root return that
  undefined, within objects omit the member, and within arrays emit `null`.

- **JSON-STRINGIFY-TRAVERSAL-1** Track ancestor object identities per stringify
  invocation, after hooks and scalar conversion. Encountering an active ancestor
  throws guest TypeError. Repeated references off the active ancestry are
  serialized at each occurrence. Arrays capture their length once and visit
  every index by increasing order, including inherited or absent values.
  Serialize a non-Array object using the replacer list when present, including
  inherited and nonenumerable named properties. Otherwise capture enumerable
  own String keys in standard order at object entry and Get each value at its
  visit. Ignore Symbol keys. Do not reselect keys after callbacks.
  Use the same VM property and accessor semantics for admitted exotics.
  Produce and quote member names and string values per QuoteJSONString.
  Apply the standard short escapes and lower-case four-digit Unicode escapes to
  remaining code units below U+0020 and to lone surrogates. Keep valid surrogate pairs
  and other nonescaped code points. Use the specified delimiters, line feeds and
  gap copies, including compact empty containers. Track output in UTF-16 units.

- **JSON-AUTHORITY-1** Use the active guest call, property, conversion and
  descriptor boundaries for every potentially observable operation.
  Callbacks, getters and conversion methods run with their specified receivers
  and existing guest authority, on the same delivery overlay and budget as the
  caller. Do not introduce ambient host access, dynamic-code admission,
  direct external effects or a job drain. A callback can invoke JSON again.
  Per-invocation traversal and cycle state cannot be shared across such calls.
  Ordinary guest exceptions can be caught with earlier callback mutations visible.
  A fuel or resource trap uses existing uncatchable rollback, including guest
  writes, staged jobs and outbound effects in the failed delivery's scope.

- **JSON-WORK-1** Charge emitted object-member key and separator output only after
  serializing its value yields a String. Key selection and retention incur their own
  work even when a getter or replacer causes omission.
  Meter work before executing it, using bounded logical chunks
  where the total cannot be predicted cheaply. Include input reads, token and
  numeric conversion, duplicate key work, property selection and copying,
  stack transitions, allocation and result creation, deduplication and equality,
  index visits, ancestor checks, and emitted and copied UTF-16 units.
  Retain inherited Get, property definition, conversion, guest call and payload
  charges. Bound live transient state over all nested JSON activations, including
  parser state, traversal frames, snapshots and key lists, pending values, string
  builders and decimal-conversion state. Deep inputs and callback-induced
  recursion cannot exhaust the host stack ahead of a logical limit.
  Validate guest-controlled sizes before variable read, allocation or copy.
  A sparse array can demand work proportional to visited indices. A byte view
  exposes indexed reads through the selected guest property operations. Selection
  and output quota checks precede any associated variable payload materialization.
  Charge aliases for each logically visited occurrence. Neither timing, caching,
  storage backend nor host pointer layout may alter any logical debit or stop.
  The authenticated schedule must define exact charges, limits, scope and
  enforcement before this family can be admitted.

- **JSON-RESTART-1** Authenticate the selected successor and its intrinsic and
  work semantics before execution and transfer. Profile 60 retains its existing
  namespace availability and rejects successor intrinsic references.
  Persist completed values and saved native references through existing guest
  encodings with stable identity. Native JSON state is confined to the active
  delivery, which may publish only at the existing quiescent boundary.
  A retry starts from the inherited pre-delivery state. After process loss,
  resume from the last durable frontier under the inherited publication and
  replay rules. Recovery must reproduce logical outcomes, callback order,
  charges, references and effects with the same inputs and budgets.

- **JSON-QUAL-1** Qualify the pinned originals and directed guest, resource,
  authority, and restart probes described in the qualification record.
  Retain exact original-harness classifications, including excluded cases,
  unsupported features and harness setup failures.

## Reserved exact tuple

| Field | Candidate |
| --- | --- |
| Script profile | 61 |
| Header following PIGIRON including NUL | `02 00 3d 00 01 00 00 00 00 00 00 00` |
| Code wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `61`, `pigiron-script-work-61` |
| Consumer checkpoint and schedule | `61+consumer-invoke-1`, `pigiron-script-work-61+consumer-invoke-1` |
| Manifest | `locked-realm-bootstrap-v28` for both tuples |
| Physical and logical layouts | Inherit the profile 60 layouts and continuation codecs |

These names and layouts reserve the successor routing and compatibility boundary.
Executable admission requires the exact work schedule and independent qualification
for the corresponding tuple. Inheriting a layout adds no offline feature admission.

## Vectors

| Vector | Requirements | Observation |
| --- | --- | --- |
| JSON-V01 | JSON-INTRINSICS-1, JSON-RESTART-1 | Two authorized compartments see identical initial namespace and method references. Save those references, publish and restore. Check identity after reopen and check that the predecessor refuses the successor names. |
| JSON-V02 | JSON-PARSE-1 | Parse duplicate spellings of the same name, including `__proto__`, and test the ordinary Object prototype. The last value is an own data property and the name keeps its original creation position. Verify the exact code units of escaped lone surrogates and the sign of parsed negative zero. |
| JSON-V03 | JSON-REVIVER-1, JSON-AUTHORITY-1 | At an earlier child visit add a sibling, delete a later child with an inherited replacement, and make a captured key nonconfigurable. The added sibling is absent from the walk, the inherited value is read and failed deletion is ignored. The root callback runs last with exactly two arguments. |
| JSON-V04 | JSON-STRINGIFY-SETUP-1, JSON-STRINGIFY-VALUE-1 | Log replacer Array entry gets and boxed entry coercion, a boxed space coercion, and a root toJSON hook. In a separate callable replacer call, check that replacing a BigInt before final type selection succeeds. |
| JSON-V05 | JSON-STRINGIFY-TRAVERSAL-1 | Serialize a repeated alias, then an active-ancestor cycle. Only the latter throws TypeError. Check an inherited later Array index after mutation and escape a lone surrogate in a member name. |
| JSON-V06 | JSON-AUTHORITY-1, JSON-WORK-1, JSON-RESTART-1 | Reenter from a getter after staging guest effects. Test sufficient and one-short budgets under the selected schedule. A stopped delivery publishes no effects and can be replayed from the inherited pre-delivery state. |
| JSON-V07 | JSON-QUAL-1 | Compare pinned original-harness records per path and variant, retaining the predecessor's harness failures and applicability metadata. Record directed probes independently. |
| JSON-V08 | JSON-STRINGIFY-VALUE-1, JSON-WORK-1 | Select a long key, observe its getter, and omit it with the replacer. With sufficient traversal fuel and output room for exactly two code units the result is `{}`. |
| JSON-V09 | JSON-STRINGIFY-VALUE-1 | A root toJSON returns a second object and the replacer receives it and returns a third. Observe zero toJSON reads on the replacements during this visit and traverse the third object's properties. A surviving numeric negative zero emits `0`. |
| JSON-V10 | JSON-PARSE-1, JSON-REVIVER-1 | Parsing a Symbol input throws during ToString. The reviver receives no calls. |

## Decisions

[Scope the guest JSON family to edition 16](../decisions/json-guest-admission.md).

## Open questions

The exact meter schedule and qualification of executable admission remain open.
Choose a bounded parser and numeric conversion strategy, a bounded traversal and
guest-call representation, and builder and snapshot representations that realize
the observable order, precharge rules, and live limits above.
