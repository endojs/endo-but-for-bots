---
id: script-coalescing
kind: registry
target: rust
depends: [script-symbols, script-bindings-and-operators, script-arrows, script-async, script-instructions, script-wire, aot-artifact, checkpoint-store, turn, fuel, test262]
affects: [LANG-PROFILE-1, LANG-COMPLETION-1, AOT-LOWERING-1, AOT-EXECUTION-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-LINK-1, AOT-RESTART-1, AOT-GATES-1, HEAP-EXECUTION-1, TURN-REPLAY-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Nullish coalescing

Implement ES2025 [CoalesceExpression][coalesce] in the strict Script goal over the
[Guest Symbols profile](script-symbols.md).

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Nullish Coalescing (20) | 1 | 1 | 1048575 | 20 | `pigiron-script-work-20` | `locked-realm-bootstrap-v8` |

Require exactly feature bits zero through nineteen.
In the existing 56-byte header, profile offset 10 carries `14 00` and required-feature
offset 16 carries `ff ff 0f 00` in hexadecimal.
Retain the inherited goal, reserved field, body length, SHA-256 source digest, sections,
and function metadata.
Use exact tuple agreement in source admission, compile/load, grants, retained artifact and
closure resolution, checkpoint open and logical import/export.
Select on a fresh group at an administrative safe point.
There is no checkpoint relabeling or implicit migration.
Earlier profiles keep their admitted source lowering, bytes, schedule and runtime semantics.
For previously admitted source compiled in profile 20, keep the inherited lowering and
metering apart from profile identity, and preserve the inherited heap Value and role encodings.

## Strict Script grammar and evaluation

Recognize the existing longest-match `??` punctuator.
A ShortCircuitExpression is either a LogicalORExpression or a CoalesceExpression.
A coalescing chain associates to the left and takes BitwiseORExpression operands.
Within admitted syntax, equality, relational, arithmetic and higher-precedence expressions
bind inside its operands.
A complete coalescing chain binds inside a conditional test, with assignment and comma
at their existing lower levels.
For example, `a ?? b ? c : d` tests `(a ?? b)` and `x = a ?? b, c` sequences after
assigning the coalescing result.

An unparenthesized logical chain may not have `??` alongside `&&` or `||`.
Reject both operator orders for both logical operators as parse-phase SyntaxError.
Cover longer chains and occurrences inside nested functions and arrows, including code
that would be skipped at runtime.
Parentheses can cover either the coalescing or ordinary logical operand, as in
`a ?? (b && c)`, `(a || b) ?? c`, `a && (b ?? c)`, and `(a ?? b) || c`.
A grouping boundary applies to the expression it encloses. A logical operator elsewhere
in a nested argument, property key, conditional arm, function or arrow body is independent.
Preserve the distinction in parsing without replacing the grouped expression's existing
Reference, name-inference or callable semantics.
An arrow that is itself an operand requires parentheses, and an arrow's concise body may
be a full coalescing expression.
Thread the inherited `[In]`, `[Yield]`, and `[Await]` contexts through both operands.
Strict Script keeps `yield` reserved. Grouped expressions and the consequent of a
conditional parse with `+In`. The conditional test and alternate inherit the current
`[In]` setting. Retain the existing formal parameter restrictions, source bounds and
expression depth accounting.

Evaluate the left operand and apply GetValue once.
An abrupt completion propagates before any right-operand work.
Return its exact Value when it is neither Undefined nor Null.
This includes false, either signed zero, NaN, empty String, Symbols, objects and functions.
For Undefined or Null, evaluate the right operand, apply GetValue once, and return its Value
or propagate its abrupt completion.
The decision examines the Value tag, with no coercion, property access, or Symbol identity
validation.
A result has ordinary value semantics, including when calling a function obtained via a
member operand.
The expression is an invalid assignment or update target, including after grouping.
Use the existing target-error handling and parse-phase SyntaxError for those cases.

The only added source operator is `??`.
Logical assignments including `??=`, optional chaining, bitwise operators, Annex B
`[[IsHTMLDDA]]`, and proper tail calls remain independently gated.
Profile 19 continues its inherited `??` source disposition.

## Artifact and verifier

Assign opcode `68` hex to `JumpIfNotNullish`, followed by the inherited branch
immediate, a little-endian u32 code-byte offset relative to the current function body.
Decode it only in this profile and profiles that inherit it, including when the bytes
are unreachable.
Keep every existing opcode and operand encoding.
The branch requires one ordinary guest Value at the top of the operand stack.
It borrows that Value and leaves the whole stack untouched on both successors.
Take the target for a tag other than Undefined or Null. Otherwise fall through.
There is no guest abrupt edge from this instruction.

Lower `left ?? right` as follows.

```text
    lower left as a Value
    JumpIfNotNullish end
    Pop
    lower right as a Value
end:
```

Use the ordinary branch relocation machinery, including branches emitted into function
bodies, formal initializers, and compiler buffers shifted into a surrounding body.
Both paths arrive at the join with exactly one result above the incoming layout.
Lower neither operand into a helper invocation or a hidden binding.
The existing equality instructions would invoke the inherited Symbol identity work;
the existing truthiness branches implement a different predicate.
Borrowing the top operand also avoids copying the String payload through Dup.

Verify target and fallthrough boundaries, complete instruction lengths, the ban on branches
to function entry, and all inherited lexical, formal, protected-region, loop, binding-pattern,
private-expression and join restrictions.
Visit this opcode at every existing branch-edge validation stage.
Apply structural ingress checks to its targets even from unreachable instructions.
Check the one-operand requirement against ordinary operand floors and tagged roles. A builder
target, canonical key, saved internal reference operand or operand below an inherited protected
floor cannot supply the tested Value.
Keep the original full role layout on both edges. Do not model it as consuming or producing
a role.
Reject backward, forward, or fallthrough edges whenever the equivalent structural edge is
invalid under the inherited verifier. No extra freedom to enter protected, loop, pattern,
or private-expression subregions occurs through the new opcode.

When the left operand suspends, wake its existing verified Await site and decide only
after it supplies a Value.
When the right operand suspends, execution has already followed the fallthrough edge
and popped the left Value.
In either case use the inherited Await layout, byte offset, scope, role and abrupt-resume
rules, including for ordinary operands or private roles belonging to enclosing expressions.
No decision flag or saved Reference is added to a frame.
A bypassed operand has no runtime Await, callback, or effects.
Apply the existing delivery rollback, Promise scheduling and resource-stop behavior.

## Work schedule

Debit one inherited instruction credit before executing the branch, on either path.
The test has no added work, point access, metadata check, value clone, or guest callback.
The bypass path costs one credit beyond the executed left operand.
The fallback path adds one existing Pop credit before the right operand starts, for two
operator credits beyond the executed operands.
No work charge depends on the Value width, cache state, or number of heap points.
Apply the normal charges to evaluated operands, including their GetValue, calls,
and suspension and wake work.
Preserve the inherited engine failure channel and committed frontier for fuel exhaustion.

## Qualification

1. Run native compiler and delivery tests for all admitted Value kinds, identity, either signed
   zero, NaN, nullish chains, operator binding, and grouped legal mixes in both operand
   directions. Use side-effecting getters/calls and an unresolvable name on either side
   to observe a single GetValue, strict left-to-right evaluation and abrupt completion.
   Include member-call receiver behavior, a dynamically computed property name,
   nested arrow bodies, callbacks, formal initializers and assignment/update-target errors.
   Exercise the classic for initializer's NoIn context and the grouped and conditional
   consequent exceptions with `for (x = null ?? ("p" in o); false;) {}` and
   `for (x = null ?? true ? "p" in o : false; false;) {}`.
   Compare with a strict ECMAScript reference for the supported cases.
2. Verify a deterministic profile 20 byte fixture with the exact header, opcode, branch
   target and fallback Pop, and an independent predecessor artifact/source control.
   Reject truncated immediates, middle-of-instruction and out-of-body offsets, entry
   jumps, underflow, role operands, unequal joins and illegal region or builder entries.
   Inject the new opcode into reachable and unreachable predecessor code.
   Exercise exact-profile refusal for compile/admission, artifact grants and load, and
   checkpoint open and import, independently mutating profile and mask. Preserve earlier
   replay including closure and Await lookup.
3. On native SQLite, suspend and reopen with Await on each operand in separate cases.
   Use side effects to distinguish replay, include fulfillment and rejection, and leave
   a prior ordinary operand or computed-key role live below the coalescing expression.
   Repeat in a protected function and exercise the inherited catch/finally ordering.
   Compare uninterrupted and reopened committed output, outcomes and fuel.
   For a non-nullish left result, make the right operand an Await expression with an
   observable call and require no call, no suspension and no scheduled reaction from it.
   Include an async arrow callback.
4. Measure the exact one- and two-credit path deltas relative to the operand work.
   Use small and maximum-length String values and dynamic Symbol and object operands to
   show fixed branch work with no probe or payload copy. Exhaust fuel before the branch
   and before the fallback Pop after a staged effect, then retry from the committed
   frontier with the exact budget. Check fuel, output order and resulting state.
   Repeat functional restart and cross-target transfer after native qualification using
   the browser adapter and reciprocal checkpoints.
5. Run the focused native shard from the pinned [Test262 corpus][test262] unmodified
   with the strict Script selector.
   Inventory the `coalesce-expression` feature and its 24-file
   `test/language/expressions/coalesce/` subtree, the conditional fixture
   `coalesce-expr-ternary.js`, the generated object computed-name
   `cpn-obj-lit-computed-property-name-from-expression-coalesce.js`, and all six
   generated `*coalesceexpressionhead-coalesce-bitwiseorexpression-*.js`
   assignment-target cases. Include the generated cases by path because their feature
   metadata does not name `coalesce-expression`.
   Require official passes for the four mixed-operator negatives and six assignment-target
   negatives with their `negative.phase: parse` and `negative.type: SyntaxError`, before
   harness or body evaluation. Preserve `flags: [generated]` for generated cases.
   The other 17 applicable strict variants in the focused inventory cover positive bodies,
   including the Symbol, conditional and computed-name fixtures. Record their official
   harness results. The pinned `sta.js` assignment to an inherited frozen property can
   throw TypeError before the body under the approved realm policy. Report each such
   harness failure at its actual phase and retain it in the strict release denominator.
   For each blocked positive body, independently exercise its guest-result assertions in
   native diagnostics with only the harness components required by that body. Record those
   diagnostic results separately from official passes.
   Of the 24 direct cases, three use unimplemented bitwise operators and two require
   proper tail calls with `flags: [onlyStrict]`, the `tail-call-optimization` feature
   and `tcoHelper.js`. Track those as independent prerequisites. Annex B
   `emulates-undefined.js` retains its `IsHTMLDDA` host disposition. Preserve the separate
   prerequisites for the generated class computed-name and `??=` assignment/computed-name
   cases. Keep the existing metadata-based dispositions, strict release denominator and
   release gate. Record exact cases, variant flags, features, includes, negative phase/type
   and preflight, harness and body outcomes in the official native report. Use the
   focused browser restart and transfer checks in step 4 for development qualification.

[coalesce]: https://262.ecma-international.org/16.0/#sec-binary-logical-operators
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
