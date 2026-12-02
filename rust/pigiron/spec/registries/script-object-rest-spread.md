---
id: script-object-rest-spread
kind: registry
target: rust
depends: [script-spread, script-binding-patterns, script-for-in, script-reflection-keys, heap-point-records, fuel, test262]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-OBJECTS-1, LANG-COMPLETION-1, LANG-ASYNC-1, AOT-FORMAT-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Strict object rest bindings and object spread

Use the pinned ES2025 [object initializer][literal], [CopyDataProperties][copy],
[ObjectBindingPattern BindingInitialization][binding], [RestBindingInitialization][rest]
and [OrdinaryOwnPropertyKeys][keys] algorithms.

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Object Rest and Spread (15) | 1 | 1 | 32767 | 15 | `pigiron-script-work-15` | `locked-realm-bootstrap-v6` |

Require feature bits zero through fourteen. Select at an administrative safe point
for a fresh group. Require exact profile agreement for artifact grants, execution,
reopen and logical transfer. The new literal grammar and instructions and the shared
copy schedule use profile 15. Keep older profiles' original binding rest behavior,
decoders, stored frame forms and charges. Profile 15 inherits the existing manifest,
descriptor taming policy, Value encodings and all admitted target authority.

## Object literal evaluation

Admit `... AssignmentExpression` as a property definition in an object initializer,
at any position among the inherited admitted data and shorthand definitions.
Use the enclosing Yield and Await parameters and enable In for the RHS.
Admit one final comma. Reject a missing operand, extra comma, or an unparenthesized
comma expression being used as one spread operand. A comma between property definitions
delimits the definitions. Parse and check the complete source, including unreachable
code. Use the original cover grammar where an object-shaped form is later refined into
a binding or assignment pattern.

Evaluate definitions left to right on one fresh, extensible ordinary target with the
executing Realm's Object.prototype. A spread evaluates its operand and GetValue once,
then calls CopyDataProperties with the empty exclusion list. Null and undefined
contribute no keys or effects after operand evaluation. An ordinary field can replace a
copy and a later copy can replace an earlier field. An ordinary replacement keeps
the original insertion ordinal. The spread operator copies keys and values without
copying descriptor attributes, prototype, source callability or exotic slots.

In profile 15 also admit the ordinary uncomputed colon prototype setter spelled
`__proto__`, including an equivalent decoded StringLiteral or IdentifierName.
Its RHS is evaluated once, without anonymous function name inference. If its Value
is null or an admitted ECMAScript Object, set the private literal target's internal
prototype to that Value. Object includes heap objects, canonical intrinsic objects and
authorized native callable endowments. Reuse exact prototype reference encoding,
identity checks and native enrollment validation. A primitive other than null leaves
the prototype unchanged. The setter creates no own property and invokes no guest setter. Reject duplicate uncomputed colon prototype setters in
one literal as an early error, including when separated by a spread or located in
unreachable code. Shorthand and any own `__proto__` key from a spread are ordinary
data definitions. When computed literal property names are admitted, a computed
`["__proto__"]` is also a data definition. These forms neither count as nor replace
the prototype setter. An ordinary own data definition always bypasses inherited
setters and inherited nonwritable data properties.
Apply duplicate-setter early errors only after resolving the expression cover as an
object literal. The repeated property names in
`({__proto__: a, '__proto__': b} = source)` are valid assignment-pattern keys.
The separately unsupported assignment form must not earn a duplicate-setter proof.

The initializer's ordinary property grammar otherwise retains its existing admission.
General computed and numeric literal keys, methods, getters and setters written in
literal syntax, and home-object rules remain adjacent release dependencies.
Spreads accept objects created by existing property definition APIs, including
accessors and supported Symbol keys. These dependencies do not change the release
denominator for a standard source that combines them with spread.

## Binding rest

The existing [binding pattern registry](script-binding-patterns.md) already admits
object rest in declarations, formals, classic for declarations, for-of declaration
heads and catch, and [for-in](script-for-in.md) adds its binding declaration heads.
Keep each context's existing declaration instantiation, TDZ, initialized-cell,
destructuring and abrupt-completion rules. Object rest ends its pattern and binds a
BindingIdentifier. An initializer, member target or trailing comma in this position
is a binding syntax error. Certify a parse-negative only after recognizing the
binding production and offending token, including arrow cover refinement and
unreachable source. Object patterns reject null or undefined before evaluating
explicit keys, even without any explicit property before rest.

For an explicit property evaluate its computed key and ToPropertyKey once, use GetV
with the original source as receiver, and initialize or assign its binding in the
inherited order. Duplicate explicit keys perform separate reads. Retain the exact
converted keys for rest. Inherited named properties and accessors can supply explicit
bindings. Finish each explicit property's default or nested binding before the next.
At rest, resolve its identifier in the inherited binding environment, allocate a
fresh ordinary Object-prototype target, then run CopyDataProperties with the retained
keys. Install the finished target in the selected binding after successful copying.
A getter during the copy, after the rest identifier has been resolved, may change
the source or delete a configurable property on the selected global binding's base.
Copying and the final binding operation still use the original source and selected
reference. An earlier explicit-property getter runs before rest reference resolution
and can affect that selection.

A declaration head is distinct from an AssignmentPattern. Destructuring assignment,
including object-rest member targets and assignment loop heads, remains in strict
ES2025 release scope. Its follow-up uses its own cover refinement, target reference
evaluation and PutValue ordering with this copy routine. No new release exclusion
follows from the implementation boundary.

## Shared copying in profile 15

For a nonnullish source apply ToObject once. Primitive Strings have virtual own
indexed UTF-16 code-unit properties and a nonenumerable length. A private boxing
equivalent may avoid materializing wrapper data or reading chunks at snapshot time.
Other admitted primitive wrappers contribute no own keys.
For explicit binding GetV, this manifest gives Number and Boolean the inherited Object
prototype methods and gives Symbol its admitted Symbol prototype. An inherited getter
receives the original primitive. For an admitted object or
native identity use its real internal own properties, including admitted exotic
indices, symbol identity and canonical intrinsic rows. A host callable uses its
authorized identity and established own shape. No iterator method is consulted.
Proxy remains outside the currently admitted object brands. Its applicable strict
ES2025 cases stay in the release denominator.

Take one ordered own-key snapshot at the start of each copy, after the preceding
property definition or explicit binding operations have completed. Use the bounded
key-only reader and canonical order from [reflection keys](script-reflection-keys.md):
array-index names in ascending order, other strings in creation order, symbols in
creation order, or the admitted exotic/intrinsic own-key order. Apply the same
virtual-key and legacy TypedArray shadow handling. Include nonenumerable candidates at
snapshot time. Validate stored ordinals across key types and do not read value payloads
just to order keys.

For each snapshot key, compare against excluded keys by exact UTF-16 units or Symbol
identity, with no conversion. An excluded key needs neither own property metadata nor
Get. Otherwise read the source's current own presence and enumerable flag. This probe
uses internal descriptor semantics and never invokes a getter. It has no prototype
fallback and reads no backing bytes solely to test virtual indexed presence.
Use the inherited String Enumerable projection where applicable, virtual metadata for
indexed exotics and canonical metadata for intrinsics. An admitted symbol descriptor
may use its bounded own descriptor record for the probe. Its stored descriptor
encoding can share a point with the value. Check a packed String’s encoded width without
materializing its code units during this probe. Do not follow a referenced object.
Skip a missing or nonenumerable descriptor. For a live enumerable own property
perform ordinary Get with the boxed source as receiver, then define the key as an
own writable, enumerable, configurable data property on the private target.
This Get is a distinct observable operation. It may call a getter and can throw.
Do not call accessors to calculate enumerability or reuse a snapped descriptor's Value
as a substitute for Get. A native metadata optimization must preserve the same phases
and charges.

An earlier Get can delete an upcoming key, make it nonenumerable or enumerable, or
redefine it with a new accessor or value. A deleted and recreated snapshot key is
visited once at its original position and uses the current own descriptor.
A newly added key missing from the snapshot is absent from the current copy.
A deleted key with an inherited replacement is skipped.
A later spread of the same source takes a fresh snapshot and observes new keys.
An ordinary bound leaf's GetV and a spread Get use their respective receivers even
when native or guest accessors cross compartments. All guest callbacks use the existing
callee authority, effects and abrupt-completion paths.
Object identities, including cycles, are copied by reference. An ordinary guest throw
preserves already performed callback effects under inherited protected handling.
The partial literal or rest target remains inaccessible to guest code.
This abstract operation does not suspend its caller. A getter that returns a Promise
contributes that Promise Value without awaiting it.

## Lowering and restart

Keep the inherited PatternObjectRest encoding and source/excluded-key typing.
In profile 15 route it to the shared copy operation after its inherited binding
reference selection. The verifier continues to derive the excluded key group's
shape and approved resume site from existing pattern instructions.
Use the same operand, reference and iterator persistence for Await in a preceding
binding key or default. Copy starts only after fulfillment and any remaining explicit
binding work. Rejection unwinds those inherited states and performs no rest copy.
An enclosing iterator, when present, follows its own normal or abrupt close rules.

For a literal using spread or the colon prototype setter, reserve this typed interval.
Offsets and immediates are function-relative little-endian u32 fields.

| Hex | Instruction | Immediate | Contract |
| --- | --- | --- | --- |
| 5b | ObjectLiteralBegin | End offset | Allocate and retain a fresh private ordinary target in an ordinary Value slot with a verifier-only literal role. |
| 5c | ObjectLiteralDefine | String key constant index | Consume one ordinary Value above the retained target and perform a direct own data definition, retaining the target. |
| 5d | ObjectLiteralSpread | None | Consume one ordinary source Value above the retained target and run CopyDataProperties with no exclusions, retaining the target. |
| 5e | ObjectLiteralSetPrototype | None | Consume one ordinary Value and apply the colon setter to the retained target, keeping it private. |
| 5f | ObjectLiteralEnd | None | Remove the literal role and expose the same retained object as one ordinary Value. |

Static data names and anonymous function name inference retain inherited definition
rules. Allow at most one direct prototype-setter instruction per interval.
Require at least one directly owned ObjectLiteralSpread or
ObjectLiteralSetPrototype instruction per interval.
Check literal nests, begin/end identity, opcode placement, immediate operands and
ingress/egress against all decoded instructions, including unreachable code.
Verify private target slots along reachable operand, lexical, protected, iteration,
pattern and spread paths. Literal items require exactly one ordinary Value above the
target; End requires the target at the top. The private target and the prefix below it
are inaccessible to other evaluation operations, including stack peeks. Extend the
inherited hard floor and exceptional-edge rules to cover literal roles nested with
profile 14 builders. Nested regions must neither overwrite the target nor consume it
as a normal receiver, argument or key. At normal End release exactly the owning role.
On a leaving abrupt edge discard each departed role and its target operand slot
before entering the enclosing handler. Protected restoration may not retain or recreate
a departed target at its former operand position. Preserve each surviving prefix untouched.

### Suspended ownership

The target already occupies an inherited operand Value slot.
The verifier derives the ordered literal roles and their exact operand positions at
each Await. The position is zero-based in the saved ordinary operand stack.
Retain the original object reference, prototype and ordinary point properties.
Use a constant-size ownership proof per pending literal, with no property scan or clone.

Use the inherited canonical frame form when the literal count is zero.
Otherwise use the 129-byte header: the full predecessor 125-byte shape followed by
the nonzero u32 literal count. Earlier optional counts may be zero in this extended
form. Count literal roles against the inherited 256 combined private-region cap and
each retained object slot against the 1,024 ordinary operand limit.
Derive the ordered path and compare its exact verified count to the header before
reading any literal slot. Compare the stored role at each slot with that path as
the slot is read.
All fields in the following Execution points are unsigned big-endian.

| Key prefix | Key suffix | Exact record |
| --- | --- | --- |
| `script-async-object-literal/` | Continuation u64, slot u32 | Begin offset u32, operand position u32, target object ID u64 (16 bytes). |
| `script-object-literal-owner/` | Target object ID u64 | Owning continuation u64, slot u32 (12 bytes). |

Slots are dense and outermost first among literal roles. Continuation and target
identities are nonzero. Capture requires distinct target identities within the
activation and absence of a backlink on each target. Stage the ordinary operands,
literal slots and backlinks atomically with continuation publication.
There are no literal-owner points for an active frame.

After the inherited frame and operand validation, restore validates exact literal
slot and backlink widths and values, and requires unique target IDs. The slot's begin offset and operand position must match the verified site.
Its target ID must match the Object Value in the saved operand at that position.
The backlink must identify this exact continuation and slot.
The target must have the expected ordinary object kind and be extensible.
Validate every role before guest effects resume. A single changed operand, slot or
backlink cannot substitute an unrelated object even if that object is ordinary and
extensible. Structural checks assume an authorized checkpoint and do not authenticate
the lineage name or detect a history rewritten consistently at all correlated points.
Use the inherited [authorized logical transfer boundary](browser-checkpoint.md).

Consume the forward slots and backlinks atomically with the inherited frame before
resuming guest execution, for fulfillment and rejection. A later Await may create
new ownership evidence for the same restored target. A failed resume restores the
prior committed frame and evidence through the enclosing savepoint.
Logical import checks all literal-slot and backlink pairs, their exact verified
paths and operand identities, unique ownership, and the absence of extra or orphan
records. Predecessor images reject either point namespace or the 129-byte header,
including otherwise valid isolated points.

A resumed later definition sees the previously stored properties and does not repeat
an earlier spread or getter. The final target can share referenced properties with
the source. If a guest exception abandons the private target, its unreachable
ordinary properties follow ordinary heap reachability. A delivery interruption
discards provisional point edits and effects together.

## Bounds and deterministic work

Before metadata iteration apply the reflection cap of 65,537 physical own slots.
For each copy bound the full retained snapshot to 65,537 combined string and symbol
candidates, including skipped descriptors, and 1,048,576 aggregate UTF-16 name units.
Include virtual index and length keys in these limits, without counting them as
physical slots. Validate the selected virtual count before entering its loop.
Use checked additions before retaining a candidate. Reuse the reflection key-only
per-slot and virtual name costs, charging each visited entry and retained String name.
The cap of 65,537 admits every key of a maximum-length primitive String, including its
length candidate. Each copy takes a fresh count and snapshot. Ordinary accumulated
target properties remain governed by normal heap, source and delivery limits.

Use the standard instruction debit for all new instructions. Pay one before
allocating the literal or rest target. The nullish spread path buys no source scan
or Get. Metadata-only primitive boxing carries no extra allocation or String copy
charge. A prototype setter pays one before changing the private prototype when its
value is Object or null, including fixed authority and point checks.
Before a rest exclusion comparison pay one plus the inherited code-unit width charge
for each String operand when both are Strings, candidate first. Stop comparing after
the first match. Mixed or Symbol pairs pay one comparison credit. Charge a surviving
candidate one before the own-presence/Enumerable probe. If present and enumerable,
pay normal Get, prototype and callback charges, then one before own definition and
one per started group of 64 UTF-16 units of a String Value before encoding the copy.
The same definition debit and String surcharge apply to ordinary definitions lowered
inside the new literal interval. These debits cover property/index/projection updates.
Capture pays one per literal before the backlink absence read, one before writing its
forward slot, and one before writing the backlink, in that order.
Restore pays one before reading each literal slot, one before its backlink read,
and one before the target kind and extensibility check, in that order.
After validation and before guest execution, pay one per forward-slot deletion
and one per backlink deletion, in that order. Process roles outermost first in
each phase. Ordinary operand and frame charges remain inherited. This ownership
work is independent of the source and target property counts.
No charge depends on physical reads, cache hits, backend layout or unrelated object
payloads. Quota or fuel failure terminates the delivery, including earlier staged
guest output. Retry from the previous frontier reproduces the uninterrupted trace.
Memory and SQLite are the first integration targets, followed by identical native and
browser logical transfer and debit observations.

## Acceptance and review

- Exercise spread with null and undefined and rest with those sources in declarations,
  formals, classic for, for-of bindings, and catch. Include a key expression that
  throws if reached by a nullish binding. A for-in head receives a String key.
  Test rest over that String, and test a nested nullish pattern such as
  `for (let {missing:{...r}=null} in {key:0}) {}`.
- Use a frozen source, an inherited property, a Symbol exclusion key with visible
  key conversion, an enumerable `__proto__` data property, and a target prototype
  with a throwing setter. Check output flags, insertion order, copy identity,
  explicit GetV, and absence of target setter calls. Check both orderings of an
  ordinary data definition and a spread with the same key. Check the colon setter
  and escaped duplicate colon setters, and distinguish copied and shorthand keys.
  Test authorized native and canonical intrinsic prototype values and the distinct
  assignment cover containing duplicate explicit `__proto__` property names.
- A copied getter removes an upcoming key with an inherited replacement, hides
  another, exposes a nonenumerable snapshot key and adds a wholly new key.
  Use two spread operands for the same source. Check the exact getter order, final
  keys and abrupt propagation from a later throwing getter. Compare own indexed
  metadata handling for sparse Array, String and Uint8Array sources.
  A source String containing a surrogate pair and a lone surrogate yields three
  indexed one-unit String Values, independently of its String iterator.
- Suspend after one completed spread, and separately before rest during an explicit
  default or computed binding key. Publish, reopen and fulfill or reject without
  recompilation. Assert exact earlier callback count, alias identity, ordinary
  receiver effects, close order in the surrounding loop when applicable, and linear
  fixed continuation metadata reads independent of the completed copy's size.
  Compare continuous, Memory and SQLite runs, then transfer in both browser directions.
- Corrupt literal intervals, role depths and Await layouts, including a same-shaped
  replacement of a private target and an exceptional edge that drops a still-live
  outer target. Replace only the saved operand with an unrelated ordinary extensible
  object, including another compartment global, and require failure before a callback
  or target write. Test mismatched and duplicate owners, orphan slots, cleanup on
  fulfillment and rejection, and either new point by itself in a predecessor image.
  Test exact cap and debit failures before a candidate probe, after a getter stages
  output, before definition and at each ownership transition.
- Run the pinned strict applicable [Test262 corpus][test262] in
  `test/language/expressions/object/object-spread-*.js` and applicable
  `test/language/expressions/object/__proto__-*.js` variants. Retain the prior
  array/call/new spread shard and rerun its 57 object-spread companion cases.
  Select object-rest bindings in declarations, formals, loops and catch by their
  production and known metadata, including exact parse negatives. Use unmodified
  harness and cases. Record unsupported companion features as gaps under the
  broad strict denominator.

The existing rest registry already specifies the observable CopyDataProperties order.
The new work is object literal admission, shared profile 15 copy limits and
metadata access, and verification of private target persistence through fixed ownership records.
V8 12.4 probes corroborated nullish spread versus rest, key conversion order,
mutation of pending keys, ordinary copied `__proto__`, duplicate setter rejection,
Symbol named evaluation in a computed literal property and identity across Await.
The successor tuple, opcode allocation, snapshot limits, per-Value copy debits and
the native-first integration gate define this development profile.

[literal]: https://262.ecma-international.org/16.0/#sec-object-initializer
[copy]: https://262.ecma-international.org/16.0/#sec-copydataproperties
[binding]: https://262.ecma-international.org/16.0/#sec-bindinginitialization
[rest]: https://262.ecma-international.org/16.0/#sec-runtime-semantics-restbindinginitialization
[keys]: https://262.ecma-international.org/16.0/#sec-ordinaryownpropertykeys
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735/test/language
