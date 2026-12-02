---
id: script-string-iterators
kind: registry
target: rust
depends: [script-binding-patterns, script-string-objects, script-iterators, script-promises, intrinsic-manifest-v4, heap-point-records, fuel]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-ROOTS-1, HEAP-RECORDS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1]
---

# Persistent String iterators

Apply the pinned [ECMAScript 2025 baseline](../upstream/ecma262.md), specifically
[String.prototype [ @@iterator ]][factory], [String Iterator Objects][prototype],
and [CodePointAt][codepoint].

## Profile and admission

Select this successor explicitly for a fresh group at an administrative safe point.

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| String Iterators (9) | 1 | 1 | 511 | 9 | `pigiron-script-work-9` | `locked-realm-bootstrap-v4` |

Require feature bit 8 and all eight predecessor bits.
Inherit profile 8 source admission, artifact framing, opcodes and verifier rules.
Inherit format 8 continuation encoding and existing heap record layouts.
Apply v4 name admission throughout artifact verification where applicable, canonical
Value decoding, global installation, and runtime dispatch.
The three new canonical object names use the existing name-encoded native reference.
Earlier profiles and formats continue to use their original manifests, semantics,
records and charges. The binding-pattern profile continues to select v3.
Maintain uniform history format and exact artifact profile and identity for grants,
execution, reopen and logical transfer across Memory, SQLite and browser stores.
Reject mismatches through the existing artifact or storage channel before dependent
guest work. An earlier history has no implicit upgrade path.

## Guest behavior

- The factory first applies RequireObjectCoercible to its original receiver.
  A null or undefined receiver throws TypeError before any conversion.
  Apply ToString once, with the string hint for object conversion.
  A Symbol primitive, including a Symbol returned by an object conversion, throws
  TypeError. The String constructor's explicit Symbol conversion is a separate operation.
- For objects, use normal ToPrimitive lookup and calls with the original receiver.
  Honor an inherited or own Symbol.toPrimitive (called with `"string"`), then
  ordinary toString before valueOf when the exotic method is absent or null.
  Preserve getter and call order and propagate an abrupt guest completion unchanged.
  A noncallable exotic method or one returning an object throws TypeError.
  Ordinary conversion skips noncallable methods, continues on object results and
  throws TypeError if neither method supplies a primitive.
- Primitive receiver lookup sees the existing virtual String properties and the
  realm's String prototype. The inherited method receives the primitive without a
  persistent wrapper allocation. The factory also accepts boxes, ordinary objects,
  and admissible String subclass instances according to their usual conversion.
  The inherited String.prototype.toString and valueOf keep their existing
  StringData brand rules. Overrides participate in conversion, and the iterated
  value is the converted primitive captured at creation, independent of later
  changes to the receiver or its properties.
- Every successful factory call creates a fresh branded, initially extensible
  iterator with the realm's canonical StringIteratorPrototype as its initial
  prototype, even when borrowed by another object or inherited by a subclass.
  This follows the factory's realm and takes no NewTarget, species or receiver
  constructor lookup. Inherit the previous profile's syntax and construction
  admission for subclasses.
- The native next method requires the String Iterator instance brand.
  Primitive receivers, the canonical prototype, objects inheriting from it, and
  other native iterator kinds fail with TypeError.
  A branded iterator retains the brand when an admitted operation changes its
  prototype, freezes it or hardens it.
  No guest getter, callback or replaceable method runs within native next.
- The cursor is a zero-based UTF-16 code-unit offset. Yield the next two original
  code units together if a leading surrogate is followed by a trailing surrogate.
  Otherwise yield the single original code unit, including any isolated surrogate.
  Advance by the yielded width without normalization or replacement.
  Combining marks and joiners form their own yields according to the same rule.
  Each next call produces a fresh ordinary object with writable, enumerable,
  configurable own data properties `value` then `done`, using the realm's ordinary
  Object prototype. Yields set done to false. Exhaustion sets value to undefined
  and done to true, clears the active source state and is permanent.
- The built-in iterator owns no return or throw method and inherits the shared
  Symbol.iterator method. Consumers continue to acquire iterators via normal
  GetIterator, cache next at acquisition and dynamically resolve return on close.
  Preserve each consumer's existing close and error rules, including return methods
  added to the iterator or supplied by an overriding guest factory.
  For-of, array binding patterns and Promise.all use the same protocol for strings
  as for other iterables. Object patterns and indexing keep code-unit semantics.

## Persistent records

Use the existing object metadata point with exact byte `0c` for the instance brand.
In Heap space, the cursor key is `14 || object ID` and the source key is
`15 || object ID || chunk number`, where `||` is byte concatenation.
Encode object IDs as u64 big-endian integers and zero-based chunk numbers as u32
big-endian integers. Admit these records only in format 9 and successors
that explicitly inherit them.

The cursor is exactly `00` when complete, or `01` followed by the source length
and next offset, both u32 big-endian counts of UTF-16 units.
An active cursor satisfies `0 <= offset <= length <= 65536`.
At creation the offset is zero.
If ToString produces more than 65,536 units, stop with the existing
`string-code-units` resource failure before capture and allocation.
The last yield advances an active cursor to length. The next call marks it complete.
Store an active source in aligned chunks of 256 big-endian UTF-16 units, with the
last chunk shortened to the source length. Preserve isolated surrogates exactly.
For `offset < length` retain every chunk from the chunk containing
`max(0, offset - 1)` through the last chunk, inclusive.
This retains the preceding unit at a chunk boundary for cursor validation.
An active cursor at length and a complete cursor carry no source chunks.
Stage allocation with its counter, metadata, cursor and source together.
Stage each advance or completion with deletion of any newly retired chunks.
Ordinary properties and prototype overrides use the inherited point layouts.
The cursor has no reference to the original object receiver or last result.
Saved aliases resolve to the same iterator with the same progress after reopen.

Validate the cursor framing, length and offset before they drive further reads.
Bound a cursor read to nine bytes and a chunk read to the exact expected size, at
most 512 bytes. Validate required touched chunks for presence and exact length
before using their units. An interior offset between a leading surrogate and its
trailing surrogate is corrupt. Use the preceding unit when required to detect that
error. Each next reads at most two source chunks even when the pair spans a chunk
boundary, and never scans the string or unrelated heap state.
Missing or malformed required records fail through the storage or engine channel.
A completed iterator does no source reads.

For 255 ASCII units followed by a surrogate pair and one isolated surrogate,
the step at offset 255 yields the pair, advances to 257, and retires chunk zero.
The next step yields the isolated surrogate, advances to length 258, and retires
chunk one. A cursor at offset 256 for the same source, with both chunks present,
fails validation before producing a result.
 Resume a pending storage operation
without replaying previously performed guest calls, writes or fuel debits.
Publication and rollback follow the existing delivery boundary for progress,
allocations and staged retirements.

## Work schedule

Inherit schedule 8 for existing operations, consumer protocol work, native entry
and calls. The v4 global descriptor count equals v3's count.

| Phase | Additional work in execution order |
| --- | --- |
| Factory | One credit before RequireObjectCoercible. Use the inherited charges for ToPrimitive and ToString. Once conversion succeeds, debit one per started 64 captured UTF-16 units before writing the source, and one before staging the iterator allocation. The capture charge applies regardless of ownership or copy optimization. |
| Native next | One credit before receiver brand inspection, including invalid and completed receivers. This covers bounded cursor and source access and the update or retirement. |
| Iterator result | One credit before allocating the fresh ordinary object and one before writing each own data property, in value-then-done order. |

From just after native entry each branded next takes four credits, including for an
astral pair, a pair spanning chunks, first exhaustion and repeated exhaustion.
Factory costs also include any guest coercion calls, string conversion and capture work.
No debit depends on host Unicode APIs, caching, store latency or chunk placement.
A fuel or storage stop discards the failed delivery's cursor transition and result
allocation along with its other provisional effects, according to the existing
delivery contract. Exact-budget retry sees the same source and prior progress.

## Acceptance evidence

- Check all v4 identities and descriptor order independently, then check locked
  reflection and inherited iterator identity in each target. Attempt construction
  of both functions and borrow each native next across Array, Map and String kinds.
  Test null, undefined, Symbol, primitives, a String box, a modified box, an
  inherited coercion method, callbacks throwing an identity sentinel, and all
  conversion fallback/error branches. Include a boxed String with a custom
  prototype and a subclass when its construction is admitted.
- Compare native and browser UTF-16 output for empty strings, BMP characters,
  supplementary pairs, isolated leading and trailing surrogates, combining marks,
  embedded NUL and pairs split between source chunks. Check result shape, identity,
  repeated exhaustion, altered prototypes and continued progress after hardening.
  Exercise destructuring (elisions, rest and early close), for-of, and
  Promise.all fulfillment with the same string sequence. A custom iterable
  returning a primitive String still violates the iterator-result object check.
- Save an aliased iterator and partial consumer across separate quiescent deliveries.
  Resume around chunk boundaries and after exhaustion in Memory, SQLite and real
  browser Wasm, including logical transfer in both directions. Compare yields,
  aliases, point changes and logical fuel. Verify exact-budget success and one
  credit short rollback. Corrupt branding, cursor framing, required chunks and
  split-pair offsets independently. Mix v9 artifacts, names and records with v8
  and verify rejection. Compare existing profile fixtures against their own budgets.
- Run a targeted development shard from the pinned Test262 corpus on native and
  browser with the explicit v9 opt-in. Include the six cases under
  `test/built-ins/String/prototype/Symbol.iterator/` and seven under
  `test/built-ins/StringIteratorPrototype/`, plus
  `test/language/statements/for-of/string-bmp.js`,
  `test/language/statements/for-of/string-astral.js`, and
  `test/language/statements/for-of/string-astral-truncated.js`.
  Include `test/language/statements/for-of/dstr/array-elision-val-string.js` as
  a staging control for the still excluded assignment loop head.
  Report every selected variant with the original harness, including locked
  descriptor conflicts, unsupported syntax or harness failures, and distinguish
  these from independent locked-shape and local semantic tests.
  Keep the official [release denominator](../nodes/test262.md) and its selection
  rules intact. Development results supply evidence for this increment.

[factory]: https://262.ecma-international.org/16.0/#sec-string.prototype-@@iterator
[prototype]: https://262.ecma-international.org/16.0/#sec-string-iterator-objects
[codepoint]: https://262.ecma-international.org/16.0/#sec-codepointat
