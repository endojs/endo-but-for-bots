---
id: string-from-code-point
kind: behaviour
target: rust
world: closed
prefix: STRFCP
depends: [string-char-code-at, reflect-call, intrinsic-manifest-v23, fuel-balance]
sources: [upstream:ecma262-string-from-code-point, upstream:ecma262-string-utf16-encode-code-point, upstream:ecma262-string-coercion, upstream:ecma262-string-getmethod, upstream:ecma262-string-built-in-metadata]
---

# Native String.fromCodePoint

## Contract

Expose `String.fromCodePoint(...codePoints)` as a locked, synchronous static method of
the shared String constructor in a successor native Script profile.
UTF-16 encoding here is a pure operation on an already validated integer.
The guest integration owns ToNumber, calls, errors, work, limits, identity and replay.
The inherited RegExp libraries continue to receive their existing inputs under their
own contracts. The new guest method can supply Strings to the Test262 RegExp harness.

## Requirements

- **STRFCP-CALL-1** Ignore the receiver, including null, undefined and objects with
  observable conversion hooks. An empty actual argument list returns the empty
  primitive String. Ordinary argument expressions and apply-list reads complete
  before entry. Within the method, convert each actual argument exactly once using
  abstract ToNumber, left to right. For objects use number-hint ToPrimitive, with
  the inherited GetMethod and valueOf/toString fallback of STRCU-COERCE-1.
  Primitive or hook-result Symbol and BigInt throw TypeError. Propagate an abrupt lookup
  or call with its exact guest throw. For each converted Number, throw a guest
  RangeError if it is nonintegral, NaN, infinite, negative or above `0x10FFFF`.
  Both zero signs are integral and contribute NUL. Compare the binary64 value
  before narrowing. Explicit undefined yields NaN and throws RangeError. Finish
  conversion and validation of the current argument before touching the next.
- **STRFCP-ENCODE-1** For each valid integer through `0xFFFF` append one unit
  equal to that integer, including NUL, surrogate values and noncharacters.
  For `0x10000` through `0x10FFFF`, subtract `0x10000` and use the upper and
  lower ten bits to form the lead unit from `0xD800` and trail unit from
  `0xDC00` respectively. Preserve order and return the resulting primitive
  UTF-16 String, including ill-formed sequences. Encoding requires no host
  Unicode scalar conversion, Unicode property lookup, normalization or replacement.
- **STRFCP-REENTER-1** Keep pending values live with ordinary dispatch and keep
  each invocation's output private and local. Fetch a later argument's
  coercion properties only when it is reached, including repeated references to
  the same object. Hooks may mutate later inputs, make nested calls, stage jobs
  or output, and throw guest values. Retain the inherited guest catch/finally
  and turn finalization semantics. The method creates no persistent scratch,
  continuation, native side effect or new root. Fuel, resource and host stops
  escape guest catch and roll back delivery, including pending guest writes,
  jobs and output. Cold replay of the same delivery from the preturn checkpoint
  reproduces the outcome, work and committed effects for the same budget.
- **STRFCP-WORK-1** Inherit the ordinary native entry debit of 1, after native
  reference validation, and ordinary caller, list acquisition, handoff and hook
  costs. For each actual argument debit 1 before ToNumber via the inherited
  metered Number helper, including its existing String and coercion charges.
  This debit also covers numeric validation, width accounting, and encoding and
  appending up to two units. For valid values, check the projected UTF-16 width
  after conversion and range validation, before appending either unit. The
  inherited inclusive output limit is 65,536 units. Crossing it takes the
  uncatchable `string-code-units` Resource stop immediately. An invalid Number
  or abrupt conversion at that step retains its own error. Use linear work and
  incremental bounded scratch, without precharging future arguments or reserving
  for the whole input. Return the owned output with no second copy debit.
  A failed debit leaves the balance for that debit unchanged, preserves earlier
  debits and prevents subsequent reads, conversions and appends.
- **STRFCP-ROUTES-1** Use ordinary property access and the existing paths for
  direct and extracted calls, Function.prototype.call, Function.prototype.apply,
  bind and Reflect.apply. Keep the verified direct-call operand-stack limit
  (1,024 slots including callee and receiver for an ordinary Call) and the
  inherited depth of 64. Function.prototype.apply retains its own nullish
  empty-list path and 65,536-entry array-like acquisition bound, checked after
  length coercion with `array-length` before indexed gets. Reflect.apply retains
  its 65,536-entry and 8,388,608-byte per-list limits and 131,072-entry and
  16,777,216-byte simultaneous list limits. Bound forwarding retains its
  65,536-argument limit, including actuals, and the 8,388,608-byte inherited
  bound-capture limit. The output-width check remains separate from these
  dispatch limits. A list getter runs during acquisition, before the first
  target conversion, even if an earlier value will fail target validation.
  An ordinary construction expression takes the inherited absent-construct
  path after argument evaluation, with no method coercion. Reflect.construct
  rejects the target before reading its argument list.
- **STRFCP-MANIFEST-1** Reserve the fresh canonical name `String.fromCodePoint`
  in candidate `locked-realm-bootstrap-v24`, a cumulative lift of v23's 219
  identities. Enumerate 220 names in UTF-8 byte order, inserting it after
  `String.fromCharCode` and before `String.prototype`. Preserve all inherited
  IDs, globals, prototypes, symbols, descriptor order and edges, adding only
  the new String owner edge and callable. Append `fromCodePoint` to the String
  constructor's own properties after `fromCharCode`. The owner edge is a
  nonwritable, nonenumerable and nonconfigurable data property. The new
  nonextensible callable has the shared Function.prototype, native call,
  absent construct, no scalar slot and no aliases. Its only own keys, in order,
  are `length` (Number 1) and `name` (`"fromCodePoint"`), both locked data
  descriptors. Use the canonical identity across compartments of the isolate.
  The v24 API lifts and projects retained v23 IDs in the established pattern.
  Projection of the new ID to v23 is absent. No ordinal, hash or address
  carries wire meaning.
- **STRFCP-ABI-1** Use the candidate tuple below with the existing named
  native reference representation, `07 11` followed by the exact 20 UTF-8
  bytes of `String.fromCodePoint` within the inherited framing. Authenticate
  the originating tuple before selecting the codec or executing. Exercise
  ordinary property values and dormant bound references through fresh-process
  SQLite reopen and typed transfer. The selected manifest must reject
  successor names on predecessor tuples, on normal decode before use or guest
  publication and on complete typed import before publication. Reject tuple
  mixing in Code, grants, schedules or references. A genuine profile 54
  history retains its v23 realm and native references, including the absence
  of this property. Earlier retained profiles keep their registered selectors,
  Code, work, records and initial realm graphs. This successor adds no grammar,
  opcode, Value tag, record family or resumption phase.
- **STRFCP-QUAL-1** Qualify the cumulative manifest and the exact native tuple
  independently, with directed native witnesses and original pinned Test262
  cases. Inventory `test/built-ins/String/fromCodePoint/`,
  `test/staging/sm/String/fromCodePoint.js` and applicable uses from the pin in
  [sources.json](../sources.json). Use the
  [dedicated Test262 inventory](../registries/string-from-code-point-test262.md).
  Record original case ID, mode, bytes and hash, harness and phase.
  Use the original runner and harness for reported results.
  Classify ordinary mutable-metadata expectations,
  unavailable independent features and harness failures by their actual cause.
  A reached applicable body failure attributable to this method blocks
  qualification. Replay the original property-escape shard and its separately
  labeled own-method diagnostic from the
  [property-escape baseline](../registries/regexp-properties-test262.md).
  Track the 432 profile 54 diagnostic cases
  previously stopped at the missing method. Their advancement or pass counts
  require fresh evidence. Later failures may belong to other RegExp behaviors,
  Unicode version differences, resource limits or harness paths. Preserve
  original denominators and attribute regressions against retained results.

## Candidate native tuple

| Field | Development candidate |
| --- | --- |
| Script profile | 55 (`StringFromCodePoint55`) |
| Header after PIGIRON including NUL | `02 00 37 00 01 00 00 00 00 00 00 00` |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `55`, `pigiron-script-work-55` |
| Consumer invocation checkpoint and schedule | `55+consumer-invoke-1`, `pigiron-script-work-55+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v24` |

Select the candidate explicitly for native development, inheriting the profile 54
RegExp property and grammar selection. Browser enrollment requires separate evidence.

## Vectors

UTF-16 units in the expected results below are hexadecimal.

| Check | Native witness and expected outcome |
| --- | --- |
| Encoding edges | Use independent UTF-16 literals for 0, -0, 0xD7FF, 0xD800, 0xDBFF, 0xDC00, 0xDFFF, 0xE000, 0xFFFE, 0xFFFF, 0x10000 and 0x10FFFF. The last two return D800 DC00 and DBFF DFFF respectively. Include a mixed sequence with separated lone surrogates. |
| Validation | Omission produces empty; explicit undefined, NaN, both infinities, negative integers, fractional values of either sign, 0x110000 and huge finite values throw RangeError. Check inherited conversions of null, booleans, numeric strings and boxed numbers. Test primitive and hook-result Symbol and BigInt. |
| Reentry and throws | An exotic getter records the original object and method call records the `number` hint. Its nested call builds a different String and mutates the next argument's hook. Repeat one reference twice. Check ordinary fallback, noncallable exotic hook, object return, and exact guest throw identity. Insert an invalid Number before a throwing later hook and observe only RangeError. |
| Routes and list acquisition | Compare direct, extracted, call, apply, bound and Reflect.apply results. Apply a list with recorded getters and an early invalid value to distinguish completed Get order from method coercion order. An exact sentinel thrown by the second indexed getter wins over a throwing coercion on the first value. Nullish list gives an empty call with Function.prototype.apply and TypeError with Reflect.apply. Check cap-plus-one stops before indexed Get and the inherited Reflect byte and shared-list stops. |
| Width and exact work | Construct 65,536 BMP units and 32,768 supplementary pairs via a legal apply list. Test 65,535 existing units followed by a supplementary value, with a later recording hook. Use a native event witness to show that the current hook runs before atomic pair rejection and that the later hook is skipped, independently of delivery rollback. Repeat with an invalid current value or a throwing current hook to check exact error precedence. From native entry, check the exact `1 + n` leaf cost for `n` primitive Number inputs, including empty, mixed width and the maximum, plus one-credit-short failures at entry and at a later conversion. |
| Delivery and references | Catch a conversion throw after a hook stages effects and verify ordinary guest behavior. Force a later Fuel or Resource stop and compare rolled-back durable state, jobs and output with the preturn checkpoint. Replay in a fresh process with controlled budgets. Save the method and a dormant bound value, reopen and transfer both base and consumer-extension tuples, compare exact work and results to uninterrupted execution, and reject altered tuples and predecessor reference substitutions. |
| Manifest | Compare every lifted v23 row and edge independently, check the owner and callable key order and exact descriptors, compare identity across compartments, and check failed construction and exact-name misses. |

## Decisions

[Native successor, bounded UTF-16 assembly and qualification](../decisions/string-from-code-point-admission.md).

## Open questions

Implementation, native qualification and any later browser selection are pending.
