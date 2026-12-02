---
id: script-new-target
kind: registry
target: rust
depends: [new-target, new-target-profile, script-wire-evolution, script-base-class-abi, script-arrows, script-bound-functions, script-async, script-generators, heap-point-records, checkpoint-store, fuel, ecma262-delete-values]
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, AOT-LOWERING-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Lexical new.target ABI

## Registered profile

| Profile | Wire | Goal | Checkpoint | Script schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- |
| 33, NewTarget33 | 2 | 1 | `33` | `pigiron-script-work-33` | `locked-realm-bootstrap-v15` |
| 33 with retained consumer delivery | 2 | 1 | `33+consumer-invoke-1` | `pigiron-script-work-33` | `locked-realm-bootstrap-v15` |

The twelve header bytes after the magic are
`02 00 21 00 01 00 00 00 00 00 00 00`.
Use the [wire evolution registry](script-wire-evolution.md) for section framing,
canonicality, source digests and exact-row admission.
Retain the four body sections, all existing layouts and features, and the exact
behavior, scheduling and bytes of every historical tuple.
Select the governing row before verification, admission resolution, or heap decoding.
The consumer tuple selects the inherited consumer delivery protocol and
`pigiron-script-work-33+consumer-invoke-1` for retained invocation.
Both lineages retain the class-builder header field introduced in profile 32.
Use the exact tuple on cold admission, resume and explicit transfer.

## Grammar and lexical context

Admit the MetaProperty using literal tokens `new`, `.` and `target`.
Whitespace, comments and line terminators may separate these tokens where the ordinary
grammar permits them.
An escaped spelling of either word fails at parse time, including in unreachable code.
Use the MetaProperty at its existing member-expression precedence with ordinary
property access, calls and other expression operators.
It yields a Value, cannot be assigned to or updated, and introduces no lexical identifier.
[MetaProperty grammar](../upstream/ecma262-new-target-syntax.md),
[MetaProperty evaluation](../upstream/ecma262-new-target-meta.md).

Script has no `new.target` context.
A non-arrow ECMAScript function provides this context to its own supported formals and
body, including ordinary, async, generator, getter, setter, object and class methods
and explicit base constructors.
A computed method name evaluates in its enclosing context as part of the surrounding
object or class expression.
Arrows, including async arrows, inherit this context through their supported formals
and bodies.
A nested non-arrow function supplies its own context.
Apply this rule before lowering even when the expression cannot execute.
A Script-level occurrence through arrows or computed keys is a parse SyntaxError.
A legal occurrence outside independently admitted syntax keeps that syntax's existing
disposition.
[Script early errors](../upstream/ecma262-new-target-script.md),
[lexical context through arrows](../upstream/ecma262-new-target-arrows.md).

The nearest non-arrow function activation supplies the value.
Initialize the activation slot before evaluating formal parameter expressions.
Ordinary call initializes it to undefined, including native-to-guest calls and bound
ordinary calls.
Construction initializes it to the effective new target's exact identity, independent
of the allocated receiver, the function whose code runs, and its public prototype.
An arrow captures the immutable value from its enclosing context when the arrow is
created and uses it on every invocation.
Retain captured undefined explicitly where a capture is required.
An arrow's `this`, method home, arguments and compartment remain independent of this
value.
[Function environment and lookup](../upstream/ecma262-new-target-environment.md),
[ordinary Call](../upstream/ecma262-class-call.md),
[ordinary Construct](../upstream/ecma262-class-construct.md).

## Construction dispatch

Use one internal operation taking a constructor, the effective new target, and the
already evaluated argument list.
An ordinary `new` starts with the callee as both constructor and new target.
Preserve inherited callee and argument evaluation order and the constructibility gate.
At each bound hop prepend the saved arguments and substitute the bound target only
when the effective new target is the current bound function by exact identity.
When it differs, forward it unchanged.
Ignore bound `this` during construction.
Preserve argument order across nested bound functions.
[Bound Construct](../upstream/ecma262-class-bound-forwarding.md).

An ordinary or explicit base guest constructor uses the effective new target for the
ordinary prototype lookup and allocation, and passes it into its activation.
Keep the single ordinary `prototype` Get and the Realm intrinsic fallback.
Keep guest throws and object/primitive return handling at their inherited boundaries.
A default base constructor has no guest activation.
A native constructor receives the resulting target at the existing native dispatch
boundary, using its admitted constructor role and existing algorithm.
The internal operation requires admitted constructors in both positions.
These are trusted dispatch inputs, with checks at each entry path where the roles have
not already been established.
At an entry accepting a distinct effective target, authenticate its exact callable
role before using it for prototype lookup or forwarding it into guest code.
For a guest constructor, validate the existing closure, class or bound-function
authority against the governing artifact and manifest. For a native target validate
the exact constructor identity in the manifest. Ordinary calls and the public
same-target construction path may reuse role validation already performed.
Do not infer constructibility from the existence of a public `prototype` property.
This row adds no public `Reflect.construct`, dynamic compilation, class heritage,
or alternate-target host API.
Direct and bound construction of existing native constructors are public witnesses.
Alternate-target dispatch can be checked by internal native vectors.
[Default prototype lookup](../upstream/ecma262-class-prototype.md),
[native construction](../upstream/ecma262-new-target-native.md).

A later derived constructor uses the same target even before its receiver is
initialized.
Its SuperCall will pass the same target through this internal operation and may need a
separate shared receiver binding while retaining this capture's immutable semantics.

## Wire and verifier

Assign single-byte opcode `75` (hex) to LoadNewTarget, without operands.
It pushes one ordinary Value from the activation slot.
The instruction performs no property lookup, invokes no guest code, and leaves
all existing scopes and private operands intact.
Function flag bit 14 (`0x4000`) denotes an arrow requiring the lexical value, including
an arrow that only forwards it to a nested arrow.
The bit is legal only with an inherited valid arrow flag combination.
Bit 15 and opcodes above `75` remain unassigned by this row.

Validate requirements over every decoded entry and instruction, including dead code.
For each arrow require the flag if and only if its own code contains LoadNewTarget or
an existing MakeFunction or ObjectLiteralMakeNamed instruction targeting an arrow with
this flag.
Each flagged arrow has exactly one lexical creation site among these instructions in the
artifact.
Its owner is a non-arrow guest function with activation context or another flagged arrow.
Reject cycles in these flagged-arrow creation edges.
This proof terminates at a non-arrow function entry and bounds work by decoded entries
and instructions under inherited limits.
Reject LoadNewTarget in Script, any unflagged arrow, and synthetic default constructors.
Computed keys reside in the actual owner entry and use its context.
Keep all inherited creation, formal, suspension and role checks.
An ordinary function nested in an arrow begins a new context, so its own loads or
arrow creations impose no capture on the enclosing arrow.
Existing codecs for the function records and the operand, reference and protected
flow proof apply to the added flag and instruction.
Profiles through 32 reject both additions, independent of reachability.

## Checkpoint and restoration

Use one Execution point for each flagged arrow.
Its key is the exact ASCII prefix `script-arrow-new-target/` followed by the owning
closure's nonzero 8-byte big-endian ObjectId.
Its contents are a single canonical profile Value, either undefined (`00`),
an Object reference (`06` followed by an 8-byte nonzero big-endian ObjectId),
or an admitted intrinsic constructor in its existing canonical Value encoding.
Apply the existing intrinsic reference bound of 130 bytes to the entire point.
Reject any suffix, other Value, unavailable native identity, stale reference, or
reference without a constructor role.
Inherit canonical native alias normalization and require byte equality on re-encode.
For example, undefined has bytes `00` and ObjectId 258 has bytes
`06 00 00 00 00 00 00 01 02`.
Point absence is distinct from an undefined capture.

Write the point when creating a flagged arrow, before the function becomes observable.
The closure, companion and existing lexical records commit atomically under the normal
turn rules.
An unflagged entry, non-arrow, synthetic function or non-function never owns this point.
A normal invocation checks exact Code, closure kind and governing profile before
using the companion.
Require the point for a flagged verified entry. When entering a verified guest
closure without that flag, check that its capture point is absent.
Native and synthetic callables without a verified guest entry need no such point
lookup on dispatch. Explicit transfer checks all owners and rejects any extraneous
companion, including one on a native-backed or bound callable.
Validate an object target with the existing bounded function/constructibility checks
and authenticate its constructor role through the applicable closure, class, bound, or
Realm record.
Validate the exact admitted manifest role for native targets.
Neither check consults guest properties or invokes a constructor.
A captured target grants no authority beyond its ordinary use as a guest Value.
It does not set the callee's compartment, Code, method home or global.

The existing continuation identity already identifies the callable and exact entry.
At async-arrow resume, recover the target from that exact closure's checked point
before executing the next instruction or applying an injected completion.
A non-arrow async or generator activation owns undefined and needs no target point.
An arrow that only forwards still needs the same restoration before creating a child.
No frame payload or historical record changes are needed by this row.
Preserve existing rules for release of completed frames and closure liveness.
The target is a durable edge from its live owning arrow; keep it through checkpoint,
transfer and any root traversal.
Use only point reads on ordinary open/dispatch/resume, bounded by the existing artifact,
frame and object validation limits.
Perform no key-prefix enumeration or activation/scope-chain search to resolve a target.

Explicit transfer checks both ownership directions in the export/import inventory.
Validate each companion's shape and target, its owning closure and verified entry,
and ensure every flagged closure, including retained continuation callees, has one
valid companion.
Validate exact governing profile, Code and grants before destination publication.
Match each transferred guest closure's artifact to its defining compartment's grant
for that artifact's source digest, using the existing guest or administrative
namespace for that compartment. A compartment holding the closure by reference
needs no grant to evaluate the defining source in order to call it.
Reject a companion in a lineage that has never registered its format.
Preserve bytes, identities, frontier and retained edges under an exact compatible
transfer. Keep administrative open lazy for cold Code.

## Work and rollback

Start with the predecessor tariffs for inherited operations.
Charge one unit for LoadNewTarget via ordinary opcode dispatch, with no additional
lookup charge.
Debit one additional unit before staging a capture point and one before looking up
the companion of a selected callable/continuation owner, including an expected-absent
lookup if required for that owner.
For a present record, debit one unit per encoded byte before decoding and validating
on read and before writing on creation.
Use the inherited limits before allocating or copying and inherited metering for
Code resolution and target validation; use no separate charge for passing the scalar
activation slot through dispatch.
When resume already validates the owner and loads its point, use that result for the
resumed activation without a second lookup.
A corruption, storage fault or fuel failure uses normal engine rollback, including
staged capture points, frontier, code and published results.
Guest abrupt completion retains the inherited commit and unwind semantics.

## Acceptance

Run native Rust compiler, verifier, VM and SQLite acceptance first.
For ASCII `1;` the profile 33 source digest is
`0caa6161d5b86864378dd4e6c040ab71b074293bc99585c9014fc1b5c9814a39`
and the Code digest is
`81d4fa3e7bc90967100c2ff116a664277ee86697f7e0785897a098e4e187df5b`.
Require exact canonical bytes from the wire evolution envelope fixture for this control.
Exercise compiler determinism independently for a constructor containing LoadNewTarget
and an arrow requiring lexical capture.

| Strict Script | Result |
| --- | --- |
| `function F(x = new.target) { return {x, t: new.target}; } [F().x === undefined, new F().x === F, new F().t === F];` | `[true, true, true]` |
| `function F(a, b) { return {a, b, t: new.target}; } const B = F.bind(null, 1); const C = B.bind(null, 2); const r = new C; [r.a, r.b, r.t === F, C().t === undefined];` | `[1, 2, true, true]` |
| `class C { constructor() { return () => () => new.target; } m() { return new.target; } } const B = C.bind(null); [new B()()() === C, C.prototype.m() === undefined];` | `[true, true]` |
| `function F() { function G() { return new.target; } return {outer: () => new.target, inner: () => G()}; } const r = new F; [r.outer() === F, r.inner() === undefined];` | `[true, true]` |
| `function F() { return { [new.target === F]() { return new.target; } }; } new F().true() === undefined;` | `true` |
| `function F() { return () => ({ [Symbol.iterator]: () => new.target }); } const o = new F()(); [o[Symbol.iterator]() === F, o[Symbol.iterator].name === '[Symbol.iterator]'];` | `[true, true]` |
| `const B = Error.bind(null, 'bound'); const e = new B; [e instanceof Error, e.message];` | `[true, 'bound']` |
| `if (false) { (() => new.target); }` | Parse SyntaxError |
| `class C { [new.target]() {} }` | Parse SyntaxError |
| `function F() { return new.t\u0061rget; }` | Parse SyntaxError |
| `function F() { new.target = F; }` | Parse SyntaxError |

- Compare lexical observation in ordinary, generator and async functions and in
  accessor, object method and class method calls, including defaults and context
  resets. Verify early errors in unreachable source and valid comment and newline
  separation. Include an ordinary arrow with neither a load nor a forwarding edge.
- Mutate unknown or mismatched wire/profile tuples, reserved bits, malformed opcode
  boundaries, Script and dead-code loads, flag mismatch, ambiguous lexical creation,
  and a captured-arrow cycle. Exercise unchanged wire 1 golden Code and grants under
  their exact prior row, and reject the new row with a predecessor reader.
- Commit a returned arrow capturing a constructor and a returned arrow capturing
  undefined. Cold reopen SQLite, call both, and create a nested arrow from a reopened
  forwarding closure. Suspend an async arrow at Await before its first use or
  forwarding, then resume after another cold reopen. Compare target identity,
  guest results, and saved-frame consumption to warm execution.
  Suspend a generator and an async non-arrow as undefined controls.
- Corrupt the companion's key, length, tag, reference and owner role, omit the point
  for a flagged closure, add one to an unflagged closure, and swap continuation Code
  or owner identity. Require selected-path failure before resumed guest work,
  no hot-path scans, and no destination publication on explicit invalid transfer.
- Exercise a bound Error with a distinct admitted new target at the internal construct
  entry. Require the target to survive the bound hop and supply the resulting Error
  prototype while preserving its Error data and prepended argument.
  Run an ordinary guest constructor and explicit base class constructor with a distinct
  target at the same entry. Require the result and any returned arrow to see that target.
  An abrupt prototype lookup prevents any guest parameter effects.
- Check exact and one-short fuel for creation, invocation, resumed forwarding and
  target load, including an allocator-frontier comparison and injected point failure.
  Compare the predecessor's committed records, grants and tariff under both readers.
- Seed a retained resolver whose consumer reply invokes an arrow that captured the
  constructor. Compare a warm reply with a fresh-process SQLite reply at exact fuel,
  including target identity, ordered outputs and one-short rollback.
  Exercise incompatible transfer for both the base and consumer tuples.
  After native acceptance, verify wire and checkpoint parity with Wasm and IndexedDB.

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` with corpus tree
SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Use identical runner, harness and corpus bytes for 33 and 32.
The focused native inventory is the intersection of the existing selected strict IDs
with the following paths under `test/language/`.

- `expressions/new.target/*.js`
- `expressions/arrow-function/lexical-new.target*.js`
- `global-code/new.target*.js`
- `rest-parameters/with-new-target.js`

The 19 selected IDs, ASCII sorted with one LF per `path#strict`, have SHA-256
`98d2a98ecca4c6e973f8b6977636d83c9cfa67c0d9aa5c962292bb879bfc6cba`.
Run the focused IDs with their actual includes and phase on both native profiles.
The two Script context cases and two escaped-token cases must certify parse SyntaxError.
The focused `unary-expr.js` also deletes ordinary non-reference expressions.
In profile 33 admit delete of a supported expression producing a value.
Evaluate its operand once, propagate abrupt completion and otherwise return true.
This includes `delete (new.target)` and the composed unary expressions in that case.
Member references keep the existing property-deletion semantics, and strict deletion
of an unqualified identifier remains an early error. Earlier profiles retain their gates.
[Strict deletion and evaluation](../upstream/ecma262-delete-values.md).
Keep cases depending on heritage, reflective construction, eval, modules or separately
gated syntax in the inventory with their independent dispositions.
Both `value-via-super-call.js` and `value-via-super-property.js` need class heritage.
The rest-parameters witness uses derived construction and no literal MetaProperty.
`value-via-reflect-construct.js` needs public Reflect.construct.
Record lockdown or harness failures at their actual phase.
Direct strict Script vectors qualify reachable behavior when an official case
cannot enter its body.

Follow the focused run with the full strict inventory delta and account for changes
outside the focused IDs by exact case, including class names computed in function
contexts and other formals and body uses.
Compare selected IDs, exclusions, phase, and outcome between 33 and 32.
Retain any independent harness or release dispositions in the official results.
