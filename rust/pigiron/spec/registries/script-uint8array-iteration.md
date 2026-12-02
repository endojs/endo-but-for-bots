---
id: script-uint8array-iteration
kind: registry
target: rust
depends: [script-template-literals, script-binary-views, script-iterators, script-indexed-descriptors, heap-point-records, intrinsic-manifest-v15, intrinsic-release, script-spread, script-for-of, script-promise-combinators, script-generators, fuel, checkpoint-store, ecma262-typed-iterator-entry, ecma262-typed-iterator-keys, ecma262-typed-iterator-values, ecma262-typed-iterator-alias, ecma262-typed-iterator-validate, ecma262-typed-iterator-witness, ecma262-typed-iterator-length, ecma262-typed-iterator-bounds, ecma262-typed-iterator-create, ecma262-typed-iterator-next, ecma262-typed-iterator-get]
affects: [LANG-PROFILE-1, LANG-BINARY-1, INTRINSIC-LIBRARY-1, AOT-FORMAT-1, AOT-RESTART-1, STORE-COMPATIBILITY-1, HEAP-IDENTITY-1, HEAP-RECORDS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-NATIVE-1, TURN-EFFECT-1, BROWSER-PARITY-1]
---

# Fixed Uint8Array iteration

## Profile

| Script profile and artifact ABI | Wire | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Uint8Array Iteration (31) | 1 | 1 | `0x7fffffff` | 31 | `pigiron-script-work-31` | `locked-realm-bootstrap-v15` |

Require exactly bits 0 through 30.
The header encodes profile `1f 00` at offsets 10–11 and mask `ff ff ff 7f` at
offsets 16–19.
The fresh-lineage consumer tuple has checkpoint identifier `31+consumer-invoke-1`
and delivery schedule `pigiron-script-work-31+consumer-invoke-1`.
The underlying Script schedule remains `pigiron-script-work-31`.
Inherit the prior bytes outside those profile changes, including opcodes, source
hash, the artifact sections and consumer pin codecs.
Require exact profile, grant, manifest and schedule compatibility at admission,
execution, reopen and transfer.
Use the existing canonical native name Value representation.
The three new names are invalid under all historical manifests, wherever retained
native Values can occur. Historical grants, native IDs, checkpoints and charges
retain their original meaning.

## Method and iterator semantics

- **UINT8ITER-CREATE-1** — After ordinary argument evaluation, check the exact
  Uint8Array internal brand of the incoming `this` value.
  Retain the object identity and check its view against its live fixed backing header.
  Primitives, other objects, the two prototypes and an object with a Uint8Array
  prototype but no internal view throw TypeError before cursor or result allocation.
  Do not consult property descriptors, the prototype chain, constructor, toStringTag
  or species to recognize the receiver.
  An empty view at the end of its buffer is valid.
  Ignore argument Values without coercing them.
- **UINT8ITER-CREATE-2** — Create a fresh ordinary Array Iterator brand with the
  original view as receiver, next index zero and the requested kind.
  Use the Array Iterator prototype, including the same native `next` as Array
  iterators, and shared Iterator.prototype identity method.
  No eager element/page acquisition occurs.
  Generic Array prototype iterator providers still accept the same receivers as before,
  including ordinary array-likes.
- **UINT8ITER-NEXT-1** — Require the Array Iterator brand and validated cursor before
  accessing a receiver.
  A completed cursor immediately produces a fresh ordinary `{ value: undefined, done: true }`
  without consulting the former receiver.
  For an active Uint8Array receiver, read the validated view and backing header and
  use the internal fixed view length.
  No own or inherited named length or backing property is accessed.
  If the cursor is at or beyond that length, complete and release the receiver.
  Both the default provider and a generic Array iterator over the same Uint8Array
  use this branch.
- **UINT8ITER-NEXT-2** — For an in-range index, keys returns its zero-based Number
  without a page read.
  Values reads that unsigned byte and returns its Number.
  Entries reads the same byte and uses a fresh ordinary intrinsic two-element Array
  with the Number index and byte value.
  Compute the byte address from checked view offset plus cursor index.
  Use zero for a missing page, and observe live writes through all aliases.
  No ordinary indexed-property callback, iterator method or prototype lookup
  occurs inside this point acquisition.
  Advance the cursor exactly once and produce a fresh ordinary, mutable result
  with own enumerable data keys `value` and `done` in that order.
  An entry Array and its enclosing result have distinct identities.
- **UINT8ITER-PROTOCOL-1** — Existing for-of, spread, binding patterns, Promise
  combinators and other enabled iterator consumers observe the new default via
  ordinary GetMethod, Call and direct iterator record operations.
  Own iterator overrides, undefined or null methods and failures keep their
  inherited dispatch and completion order.
  The native iterator has no newly installed `return` method.
  Ordinary IteratorClose may still call a guest-supplied return method.
  TypedArray constructor overloads and non-iterator surfaces are outside this change.

With fixed, unshared buffers there is no guest execution between witness inspection
and byte acquisition, or between cursor advancement and a result.
A malformed view, backing header or page is an engine/storage failure, with normal
rollback. It cannot emulate a detached or out-of-bounds but well-formed ECMAScript view.
A future profile with mutable buffer bounds must create a fresh witness on each active
step. If the receiver is then out of bounds, TypeError precedes cursor advancement.
A previously exhausted cursor must stay exhausted regardless of a later backing
extent change or detachment.
The generic non-typed Array Iterator path retains its independently qualified policy.

## Heap and point work

- **UINT8ITER-STORE-1** — Reuse the [Array Iterator records](script-iterators.md)
  with Heap metadata key `01` + iterator object ID and cursor key `11` + the same ID.
  All fixed integers are big-endian.
  Metadata bytes are `0a` followed by kind byte `00` (keys), `01` (values) or `02`
  (entries). The active cursor contains `01`, u64 next index and the canonical
  reference to the view. The completed cursor contains only `00`.
  For iterator ID 42 iterating values of view ID 258, the cursor key hex is
  `11000000000000002a`. At index one the value is
  `010000000000000001060000000000000102`.
  The active receiver edge keeps the view and therefore its backing identity live.
  Do not store a page, witness, length snapshot, synthetic iterator brand or
  native-provider bit in the cursor.
  Validate references and each bounded point with the inherited rules.
- **UINT8ITER-STORE-2** — Persist committed cursor state independent of how it was
  obtained. An executing native next does not suspend.
  A guest continuation may retain the iterator, a captured next method or an
  ordinary iterator record under existing Await, Yield and for-of rules.
  Reopen and resume through the original frame home and normal alias graph without
  reacquiring the iterable or reading unrelated cursors or backing pages.
  A failed delivery discards changes to cursor, result objects, allocations, backing
  bytes, jobs and outputs together. Read bounds and atomics apply to SQLite and
  browser/native transfer.
- **UINT8ITER-METER-1** — At profile 31 use the following incremental debits,
  excluding ordinary call, source, protocol and other caller costs.
  Each debit occurs before its work.
  A length debit covers the internal typed path checks and permits reusing the same
  already-read fixed view and backing metadata within that one step.
  This does not cache metadata between calls.
  Key and completed paths never acquire byte pages. Value and entry active paths
  acquire exactly the logical page point for that byte, whether present or absent.
  The active typed branch acquires one view header and one backing header.
  No probe of unrelated record IDs or range query is permitted.

| Operation | Incremental credits and order |
| --- | --- |
| Call a new typed provider | 1 before checking the receiver and backing header, then 1 before iterator and cursor allocation on success. Invalid receiver costs the validation debit only. |
| Array Iterator next | 1 before cursor work, covering iterator brand and cursor acquisition plus cursor update. |
| Active typed receiver | 1 before acquiring and validating the view and backing records and deciding whether the index is in range. |
| In-range value or entry | 1 before the addressed byte page read. Charge the same for a live or missing page. |
| Entry Array | Inherited 1 local allocation credit and 1 per own element written, for 3. |
| Every result object | Inherited 1 local allocation credit and 1 per own data property written, for 3. |

The next subtotals are 4 for an already completed iterator, 5 for first exhaustion
or an active keys step, 6 for values and 9 for entries.
Whole-delivery budget comparisons also include the caller and the ordinary native call.
Use checked arithmetic and inherited quotas. The bounded byte view establishes the
safe range for the byte offset plus an in-range cursor index.
The cursor encoding remains bounded by the existing u64 array-like domain.

## Guest vectors

Each row runs as an independent strict Script. The manifest qualification also inspects
locked descriptors that differ from unmodified upstream primordial descriptors.

| Requirement | Probe | Outcome |
| --- | --- | --- |
| UINT8ITER-CREATE-1 | `const p = Object.getPrototypeOf(Uint8Array.prototype); let n = 0; for (const v of [undefined, null, 0, [], p, Object.create(Uint8Array.prototype)]) { try { p.values.call(v); } catch (e) { if (e instanceof TypeError) n++; } } n;` | 6. |
| UINT8ITER-CREATE-2 | `const v = new Uint8Array([8]); const a = v.values(), b = v[Symbol.iterator](); [v.values === v[Symbol.iterator], v.values === Array.prototype.values, a === b, a.next === [].values().next, a[Symbol.iterator]() === a];` | true, false, false, true, true. |
| UINT8ITER-NEXT-1 | `const v = new Uint8Array([9, 8]); Object.defineProperty(v, 'length', { get() { throw 42; } }); const i = v.keys(); const a = i.next(), b = i.next(), c = i.next(), d = i.next(); [a.value, b.value, c.done, d.done, c !== d];` | 0, 1, true, true, true. |
| UINT8ITER-NEXT-2 | `const b = new ArrayBuffer(4097); const v = new Uint8Array(b, 4095, 2), a = new Uint8Array(b); const i = v.entries(); a[4095] = 4; const first = i.next().value; a[4096] = 7; const last = i.next().value; [first[0], first[1], last[0], last[1], i.next().done];` | 0, 4, 1, 7, true. |
| UINT8ITER-PROTOCOL-1 | `const v = new Uint8Array([6, 7]); const before = [...v]; Object.defineProperty(v, Symbol.iterator, { value: function* () { yield 8; } }); const [x] = v; [before[0], before[1], x, v.values().next().value];` | 6, 7, 8, 6. |

See the [qualification inventory](uint8array-iteration-test262.md) for durable,
checked-fuel and cross-backend controls.
