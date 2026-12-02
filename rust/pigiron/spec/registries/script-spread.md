---
id: script-spread
kind: registry
target: rust
depends: [script-bound-functions, script-for-in, script-iterators, script-async, script-wire, heap-point-records, fuel, test262]
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-ARRAY-1, LANG-COMPLETION-1, LANG-ASYNC-1, AOT-FORMAT-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, TURN-QUIESCENCE-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Strict iterable spread

Use pinned ES2025 [ArgumentListEvaluation][arguments], [EvaluateCall][call],
[EvaluateNew][new], [ArrayAccumulation][array] and [IteratorStepValue][step].

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Iterable Spread (14) | 1 | 1 | 16383 | 14 | `pigiron-script-work-14` | `locked-realm-bootstrap-v6` |

Require feature bits zero through thirteen.
Inherit profile 13 and use the same manifest and Value encoding.
Select the successor at an administrative safe point for a fresh group.
Require profile agreement across artifact admission, reopen and transfer.
Profiles through 13 retain their syntax, decoders, stored frame forms and charges.
The successor tuple and quotas below define this development profile.

## Source and evaluation

Admit `... AssignmentExpression` at any list position in the already admitted call,
parenthesized new-argument and Array literal productions.
Use the enclosing Yield and Await grammar parameters with In enabled.
Keep inherited call and new precedence and use the original call Reference semantics
through parentheses. Admit the standard trailing comma and elision productions.
A trailing comma after a spread contributes no value or hole. In an Array literal a
further comma contributes an elision. Call and new argument lists have no elisions.
A missing RHS, an argument-list elision or malformed punctuation is a syntax error.
For example, `f(...)`, `new C(...xs,,)` and `[...]` fail even in unreachable code.
Parse the complete source, including unreachable code, using the existing context,
cover and early-error rules. Preserve the inherited classification of other syntax.

Evaluate a call's callee reference and GetValue once before evaluating any argument.
For a dot or computed reference, evaluate the base and key, convert the key and run
the property Get in the inherited order. Capture the same resulting receiver that
the non-spread call would use. A computed key, accessor or callee expression may
throw before any argument is evaluated. Preserve the extracted function and receiver
even if an argument changes their original bindings or object properties.
Construction evaluates and gets its constructor once before its argument list.
Check the callee's callability or constructibility only after all arguments have been
evaluated. Dispatch once through the ordinary guest/native Call or Construct machinery,
including bound functions and exact inherited exception and effect semantics.

Evaluate list items left to right. Evaluate each expression once and complete
GetValue before advancing.
For a spread item, acquire a synchronous iterator through the existing protocol
and exhaust it before starting the next list item.
Capture next once at acquisition, call it with the original iterator as receiver,
and observe the result's done before value. A truthy done completes that item without
a value lookup. Append a yielded undefined as an actual entry.
Iterator acquisition or stepping failures propagate the exact exception.
Neither argument nor Array spread invokes IteratorClose. A throw during iterator
access, call, next lookup, next call, done or value lookup, a malformed protocol
result, or a later expression's throw triggers no return lookup or call by the
spread consumer. Later expressions start only after the preceding spread has
already exhausted its iterator. A surrounding consumer, such as for-of, still
follows its own close rules on the propagated completion.
An engine resource or fuel stop performs rollback and no guest close.
The iteration opcode never suspends the enclosing activation. A guest async method
called by the protocol can return a Promise using ordinary Call behavior. Spread
does not await it or consult Symbol.asyncIterator. An explicit await in a spread
operand occurs before acquisition and uses the normal Await rules.

An Array literal yields a fresh intrinsic Array with the computed length.
Elisions advance the logical index without defining a property.
Spread uses iterator results, so input Array holes produce actual values from the
iterator, including inherited indexed properties or undefined.
Every plain or spread value becomes an own writable, enumerable, configurable data
property at its exact index. Creating it consults neither inherited setters nor a
constructor, species or guest method. Keep the ordinary intrinsic prototype and
Array length metadata. The fresh Array is semantically private during evaluation.
A private sparse accumulation followed by Array materialization is equivalent for
admitted guest behavior and is the charged representation for this profile.

## AOT and private control flow

Use the existing function framing and append these opcodes. Multibyte immediates are
little-endian. An offset is function-relative and identifies an instruction boundary.

| Hex | Instruction | Immediate | Stack and control contract |
| --- | --- | --- | --- |
| 56 | SpreadBegin | Kind u8, end offset u32 | Consume the normal (receiver, callee) group in bottom-to-top order for kind 0; pop only callee for construct kind 1; pop nothing for Array kind 2. Install the typed private builder and fall through. |
| 57 | SpreadAppend | None | Pop one ordinary Value and append it to the innermost builder. |
| 58 | SpreadIterate | None | Pop one ordinary iterable Value, exhaust the synchronous protocol and append its items to the innermost builder. |
| 59 | SpreadHoles | Nonzero count u32 | Advance the innermost Array builder's logical index. No operand is consumed. |
| 5a | SpreadEnd | None | Consume the matching builder, assemble the call or construct argument vector or materialize the Array, and push one ordinary result on normal completion. |

The compiler uses this interval only for an admitted list containing spread. Keep the
inherited fixed-arity or literal lowering for other lists.
At an argument or element expression inside the interval use ordinary expression
lowering, including nested builders. SpreadAppend and SpreadIterate consume exactly
one Value above the owning base after each operand finishes. A hole instruction
may coalesce adjacent elisions into one count.
No guest or artifact operand can name a builder identity or individual entry.

Before dataflow, identify disjoint or properly nested begin-to-end intervals in each
function. Require a forward matching end offset, one end per begin, each member
opcode inside its statically innermost interval, valid kind and immediate restrictions,
and at least one directly owned SpreadIterate per interval.
Check these constraints across the complete decoded instruction stream, including dead
code. Reject branch edges that enter or leave the middle of an interval. Normal
entry is through its begin and normal exit through its end. Check protected-phase
boundaries with the inherited combined nesting and no-ingress rules.
No branch can skip an opener or use an end as an alternate exit. Internal expression
jumps can land at an element expression's common join within the same path.

Verify reachable operand, lexical, completion, loop, pattern and private builder
paths together. Each builder entry records its kind, begin/end identity and the
ordinary operand height after its opening group is consumed. This height is its base.
The base of the innermost active builder is a hard operand floor.
For every reachable instruction, verify that all evaluation accesses to the ordinary
operand stack are at indices at or above the active floor. Count reads and replacements
as well as pops, including peeks and Dup/Dup2. Require the number of operands available above the floor to cover
the instruction's full input. An instruction cannot temporarily underflow the floor
and repair its stack height or operand kinds with its outputs.
The unchanged prefix survives every normal edge. Require exact shape and builder
identity agreement at joins in addition to this per-instruction check.

For a nested SpreadBegin, check and consume the opening group under the enclosing
floor before installing the new builder. The child base is at or above the parent
base, and the entire prefix below the child base stays unchanged until the child
is retired. Append and Iterate require exactly one ordinary operand above the
innermost base. Holes and End require exactly its base.
End retires only its matching innermost builder before pushing its result under the
enclosing floor. Reject stray builder state on a normal function exit. Bounds on source, code, decoded operands and verifier states
continue to apply. No runtime safety relies on invariants of unchecked dead code.
The trusted compiler validates spread syntax in unreachable source even when it omits
the resulting instructions.

Verify each exceptional successor from the post-consume, pre-result operand state.
All input accesses and removals at the throwing instruction obey the same floor
even when only its exceptional edge is taken.
Require the destination's builder path to be a prefix of the source's resulting path.
Retire builders left by the edge in innermost-first order before entering an outer
handler or executing a recipient loop's close. Trimming may drop operands protected
by those retired builders, but the transfer must retain the unchanged operand prefix
below every surviving builder's base. A target phase's restored values or entry
operands cannot occupy slots below the innermost surviving floor.
There is no active spread iterator on an edge outside SpreadIterate. A failed terminal
dispatch follows inherited abrupt routing with its builder already retired.
Preserve enclosing statement completion and finally order.

## Durable builders

Allocate a nonzero u64 builder identity from the monotone big-endian Allocation
counter `script-spread`. Absence means zero; a present record is exactly an unsigned
big-endian u64 with nonzero value. Read and validate the fixed-width record before
allocation. Exhaustion is a resource stop.
An active builder belongs privately to one activation; a suspended builder belongs
to exactly one verified continuation slot. Do not place these identities in guest
Values, properties or host results. Point writes use the enclosing delivery savepoint.
Retirement deletes every builder point without publishing the builder. Completed
arrays and separately staged guest effects follow the ordinary publication rules.

The next table uses unsigned big-endian integers and ASCII prefixes in Execution space.

| Key prefix | Key suffix | Exact record |
| --- | --- | --- |
| `script-spread-builder/` | Builder u64 | Begin offset u32, kind u8, owner tag u8, owner frame u64, owner slot u32, next logical index u32, entry count u32, canonical Value bytes u32. |
| `script-spread-callee/` | Builder u64 | Call or construct callee Value. |
| `script-spread-receiver/` | Builder u64 | Call receiver Value. |
| `script-spread-entry/` | Builder u64, dense entry index u32 | Logical index u32 then one canonical Value. |
| `script-async-spread/` | Continuation u64, slot u32 | Begin offset u32, builder u64. |

The builder header is 30 bytes. Active owner tag 0 has both owner fields zero and may
occur in the overlay only. Suspended tag 1 has a nonzero continuation ID and its
zero-based slot. No other tag is valid.
Callee and receiver records each admit at most 131,073 bytes; entry records admit at
most 131,077 bytes. The canonical Value byte total includes callee and receiver where
present and each entry Value, with the fixed logical index excluded.
Array builders have neither call point; construct builders have no receiver point.
For a call or construct, logical index equals dense index, and next index equals
entry count. Array entry logical indices are strictly increasing below next index.
Elisions and trailing holes have no entries. A live builder may have zero entries.

When an Await site retains one or more builders, use the 125-byte frame header form:
the inherited 105-byte protected base followed by u32 counts for for-of, patterns,
binding references, for-in, then builders. Allow zero predecessor counts in this
extended form. Its builder count is nonzero. With zero builders preserve the exact
inherited canonical form. The 12-byte builder slots are ordered outermost first.
Derive site and builder kinds and nesting from the retained artifact's verified await
site. Check fixed counts, scope/loop/pattern shapes and the builder path before using
variable fields. Validate unique builder identities, exact owner backlinks, kinds,
bounds and aggregate counts when restoring. Admit pending reaction and runnable job
ownership only as in inherited async validation. Capture, restore and consume slots
atomically with continuation ownership transitions. A later suspension of the same
activation transfers ownership of the same builder identities rather than rewriting
their entries. Inherited async serialization and restore retain the ordinary operands
below the builder floor verbatim, preserving their identities and order.
Restore reads fixed builder metadata only until a later operation needs a specific Value. Await rejection retires the abandoned builders via normal unwind,
with no replay and no spread close.

Allocate and append each entry at most once in the ordinary forward path.
Terminal assembly reads each needed Value point once with a bounded read, in order:
callee if present, receiver if present, then entries by ascending dense index.
Start a checked, decreasing byte allowance at the header's declared canonical Value
byte total. Before decoding or retaining each Value, subtract its actual record width,
excluding the fixed logical index of an entry. Include the receiver and callee when
present. A Value that exceeds the remaining allowance is invalid persisted state.
Stop at that point, before retaining the Value, reading later points or invoking
the terminal call. Require a zero allowance after the last Value point.
This prevents a header that understates the total from admitting excess materialization.
For an Array, allocate through the existing intrinsic Array path with the final length
and define stored indices in order. Use a dense argument vector for dispatch.
Retirement deletes dense entries, call points and header from known fixed metadata.
Abrupt retirement needs no Value reads and scans neither holes nor unrelated records.
Runtime validation rejects invalid or missing points when needed, malformed Values,
invalid index order, mismatched totals, and wrong owner/site/type.
Validate referenced identities and native endowment enrollment before a restored
Value participates in dispatch or materializes as an Array entry, using inherited
identity and authority rules. Store ordinary reference edges, without walking or
copying the referenced object graphs.
Explicit logical import validates complete builder ownership, counts, byte totals,
indices, exact keys and referenced Values, and rejects orphan or predecessor records.
A present Allocation counter must have the canonical record above and be at least
the greatest reachable builder ID. An image with any reachable builder requires
the counter. A predecessor image rejects that Allocation key even without any builder
or continuation sidecar. A profile 14 image may retain a valid high-water counter
after retiring all builders. Explicit import can enumerate the supplied image. A normal cold reopen and wake cannot.

## Schedule and limits

Apply inherited instruction, guest callback, property access and iterator debits.
Each spread iteration uses the existing acquisition and IteratorStepValue metering,
including the terminal done probe. Use this common path for native and guest iterables.
The builder costs below buy its storage and assembly work. Quotas and debits do
not depend on storage pages, cache hits or physical buffer copies.

- Cap each call or construct argument count and each Array builder's stored entry
  count at 65,536. This matches the profile 13 combined argument limit and bounds
  dense output while sparse length retains the full Array range. Cap Array length at
  2^32 − 1 and its last possible data index at 2^32 − 2.
  Cap each builder's canonical Value bytes at 8,388,608, including callee and receiver.
  Across builders in one activation, cap entries at 131,072 and canonical Value bytes
  at 16,777,216. Check with bounded arithmetic before storage or assembly.
  Check activation totals in constant work per append, independent of nesting depth.
  Restore can reconstruct those totals while it validates the fixed headers for live slots.
  Count builders against the inherited 256 combined private-region limit, and keep
  the 1,024 ordinary operand limit. Distinguish resource exhaustion from guest throws.
- Pay one before allocating a builder identity and one before staging its header.
  For each call Value saved, pay one before staging it and the inherited String
  surcharge of one per started group of 64 UTF-16 units before encoding it.
  For each value appended, pay one before staging its entry and one before updating
  the header, plus that String surcharge before encoding. Check the post-append
  quotas before these debits. For holes pay one before advancing/staging the header,
  independent of the number of holes. The spread protocol can already have run when
  an append's quota or debit fails. The enclosing delivery rolls back those effects.
- On frame capture and restore, after all inherited frame fields, pay one credit per
  builder slot before its bounded header and slot validation and ownership transition.
  That debit covers the paired slot write or removal. No per-entry work or debit
  occurs at that suspension boundary.
- At successful finalization pay one before reading each required callee, receiver
  and entry point, plus the inherited String surcharge before retaining each read
  String. For Call or Construct pay one per final argument before assembling the
  vector. For Array pay one before allocation and one per stored entry before direct
  definition, independent of holes. Finish assembly and retire before invoking the
  terminal Call or Construct. Apply its ordinary charges thereafter.
- Pay one before each point deletion during retirement, including header and fixed
  call points. Use the same retirement schedule on normal and abrupt paths.
  A failed debit or backend interruption rolls back builder edits, pending work,
  the staged frontier advance and staged output together. A retry starts from the
  committed frontier and reproduces the uninterrupted effects exactly once.

## Acceptance and Test262

- Run instrumented ordinary calls, method calls and new with interleaved plain and
  spread expressions. Check key conversion and callee Get before iterator acquisition,
  stable captured receiver/callee across argument mutation, late TypeError on a
  noncallable or nonconstructible callee, and skipped later expressions after an
  abrupt item. Use native, bound and guest terminal targets.
- Exercise each throw or TypeError boundary in acquisition and stepping, and a
  subsequent expression throw after normal exhaustion. Use a throwing return getter
  and require zero spread return observations. Contrast an enclosing for-of body,
  whose own return runs on a propagated leaving completion.
- Check the sparse result of `[, ...[, undefined],,]`, including length 4, absent
  indices 0 and 3, present undefined indices 1 and 2, and own descriptor flags.
  Use an inherited input index, strings containing a surrogate pair and a lone
  surrogate, and a done result whose value getter would throw.
- Persist a pending Await in a later ordinary element, later spread RHS and nested
  argument expression. Mutate original call bindings and iterator methods before
  settling. Reopen through Memory and SQLite without compilation and transfer both
  ways with the browser target. Fulfillment and rejection match uninterrupted traces,
  including receiver identity, exception order and fuel. With N prior entries and
  M wakes, trace capture/restore work proportional to M fixed slots plus N entry
  puts and final loads/deletes. Include a failing debit immediately after a callback
  stages an effect, during assembly, and during retirement.
- Verify malformed kinds, counts and end offsets, orphan records, duplicate slot
  owners, dead-region branch ingress, verifier stack mismatches and tampered await
  paths fail through their existing admission channels. Mutate a reachable region
  with a live ordinary Number below its base. Insert `Pop; Constant(new Number)`
  at the base so the old operand is replaced by an operand of the same kind and the
  final stack height and join shape are unchanged. Reject the Pop itself. Repeat
  with Dup or Dup2 peeking below the floor, and with a nested opener whose call
  group would consume an enclosing protected operand. Test that an exception may
  unwind an inner builder and trim its abandoned prefix while preserving a surviving
  outer prefix. Reject exceptional routing below any surviving builder's base.
  Give a builder a small but structurally plausible byte claim with multiple valid
  large Value points. On terminal assembly require corruption at the first point
  exceeding the decreasing allowance. Trace that no later entry is read or retained.
  In an imported image corrupt the allocation counter's width or value, lower it below
  a reachable ID, remove it with a live builder, or insert it alone in a predecessor
  image. Reject each mutation. Test exact quota boundaries independently of source
  length and artifact operand limits.
- Run pinned [Test262][test262] strict Script variants in
  `test/language/expressions/array/spread*.js`,
  `test/language/expressions/call/spread*.js` and
  `test/language/expressions/new/spread*.js` as a focused development shard.
  Include strict cases for iterator failures and argument evaluation, and applicable
  async-function cases exercising Await in these positions.
  Use source as written with prescribed includes.
  Existing independently unsupported grammar or built-ins stay in the release
  denominator under their established dispositions. Use focused fixtures for resource
  stops, persistence and exact metering separately from upstream results.

## Evidence and review points

ES2025 calls IteratorStepValue with abrupt propagation in both spread algorithms.
Neither algorithm contains a closing edge. A local V8 12.4 probe exercised five
forms (method, construct, Array, noncallable and nonconstructible targets) and nine
iterator/later-expression outcomes for each, including an abrupt done or value
getter and a malformed result. The spread return getter was never observed.
The success trace read the callee first, obtained next once, observed done before
value, exhausted the iterator, evaluated the following item, then invoked the method.

The successor tuple, sidecar ownership layout, resource caps and work schedule are
the engineering choices for profile 14. The semantics of evaluation, iterator close,
holes and abrupt propagation follow ES2025.

[arguments]: https://262.ecma-international.org/16.0/#sec-argument-lists-runtime-semantics-argumentlistevaluation
[call]: https://262.ecma-international.org/16.0/#sec-evaluatecall
[new]: https://262.ecma-international.org/16.0/#sec-evaluatenew
[array]: https://262.ecma-international.org/16.0/#sec-runtime-semantics-arrayaccumulation
[step]: https://262.ecma-international.org/16.0/#sec-iteratorstepvalue
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735/test/language/expressions
