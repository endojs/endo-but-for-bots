---
id: script-optional-chains-and-logical-assignment
kind: registry
target: rust
depends: [optional-chains-and-logical-assignment, script-private-class-elements, script-object-methods, script-template-literals, script-coalescing, ecma262-optional-punctuator, ecma262-logical-assignment-punctuators, ecma262-chain-left-hand-side, ecma262-chain-evaluation, ecma262-chain-grouping, ecma262-chain-call, ecma262-chain-tag, ecma262-chain-assignment-target, ecma262-chain-property-reference, ecma262-chain-super-reference, ecma262-chain-reference-access, ecma262-private-delete, ecma262-logical-member-assignment]
affects: [CHAIN-GRAMMAR-1, CHAIN-EVALUATE-1, CHAIN-ASSIGN-1, LANG-PROFILE-1, AOT-LOWERING-1]
---

# Optional chains and logical assignment in strict Script

## Syntax and admission

Add optional public dot and computed access, optional private access and
optional call. Accept sequential ordinary and optional access or call
segments in the same chain.
Bracket expressions and argument lists inherit their grammar parameters,
including comma expressions, spread, await and yield where admitted.
A private segment uses the canonical decoded description and the existing
nearest lexical owner, including the distinction between heritage and the
formed class body.
Validate every private use even when its receiver is statically nullish.
Apply the decimal-digit lookahead to `?.`; `a?.3:b` is a conditional with
a decimal literal.
Keep inherited precedence, associativity, ASI and strict early errors.
Proper tail-call behavior remains separately gated.

The optional expression itself has an invalid assignment target type.
Reject use as a direct simple, compound, logical, update, destructuring or
iteration assignment target, also through grouping.
An ordinary member outside the chain, as in `(a?.b).c ||= f()`, is a valid
target even if its eventual receiver is nullish.
An ungrouped optional chain cannot be the constructor operand of `new` or
directly precede a tagged template. Preserve the template error across a
line break.
`new (a?.b)(args)`, `new A()?.b` and a grouped optional expression used
as a tag have their ordinary construction and tag behavior.
`super?.x`, `super?.()` and `super.#x` are syntax errors.
`super.x?.()` uses the ordinary lexical super reference when it is available.
A chain continuing after an admitted super call starts from its result.

Admit `&&=`, `||=` and `??=` for inherited simple strict names and for
public, super and private member targets, including grouped targets.
Check invalid targets and private lexical errors before reporting an
unimplemented disposition for an unrelated feature.
Keep the inherited admission gates for Module, dynamic import, direct and
indirect evaluation, asynchronous iteration forms, generator and async
combinations, regular expressions and other independent features.
Optional call of the intrinsic eval, if admitted later, would be indirect.

## Optional segments and their consumers

Evaluate the base once, get its value once, and execute the nullish test
only at each optional segment.
Null or undefined ends that chain. Skip every remaining contiguous segment,
including its computed keys, their conversions, arguments, spread iteration,
property reads and calls. Values such as false, zero, empty String and NaN
continue. The base evaluation and its GetValue can throw before the test.
A nonoptional segment in a continued chain preserves its ordinary error
order. In particular `a?.b.c` can throw after a successful `a?.b`.
Grouping ends propagation, so `(a?.b).c` can throw on the value produced by
the inner short-circuit. Grouping alone preserves the successful final
Reference. A comma or logical expression returns a Value.

A call reads the selected callee once before evaluating arguments. Its
property receiver is the saved base, or effective this for a super
reference. This holds for `a?.m()`, `a.m?.()`, `a?.m?.()`,
`(a?.m)()`, `(a?.m)?.()` and corresponding private and spread calls.
A plain callable Value or strict name call uses undefined as this.
An optional call skips arguments only when its callee is nullish. Otherwise
the ordinary call evaluates arguments before reporting noncallable TypeError.
An unconditional outer call after grouping evaluates arguments even if
the inner chain short-circuited, and then throws.
A grouped tag uses the same receiver rule and performs the ordinary
template-site and substitution evaluation even if the inner chain produced
undefined. Keep inherited template object identity.

Delete evaluates the chain in Reference-consuming context. If it
short-circuits, return true. A live terminal public reference uses ordinary
strict Delete, with no Get of that terminal property. If the live terminal
result is a Value, evaluate it for effect and return true.
Reject delete of a terminal private reference, including optional and
parenthesized forms, even when it would short-circuit.
Reading a private member earlier in a chain remains valid if its terminal
delete target is public or its terminal form is a call.
Strict delete of a name remains an early error.
An ordinary terminal super reference raises ReferenceError under Delete.

## Logical assignment

Form the Reference and perform GetValue before choosing the arm. For
ordinary and super computed targets evaluate the key expression once and
canonicalize the key during GetValue. Ordinary computed evaluation reads the
base Value, then evaluates the key expression and gets its Value. GetValue
checks the base before invoking ToPropertyKey. Super first gets effective this,
including the uninitialized-this check. It then evaluates the key expression,
selects the current home prototype, checks that base and converts the key.
The recorded key is the canonical String or Symbol. Retain the selected super
base and effective this through RHS evaluation and any suspension in the RHS.
For private targets perform the inherited lexical and brand checks and
retain the ordinary base Value for PutValue. The RHS can reenter any
admitted callable and mutate properties. Its execution changes neither
the evaluated base nor the selected canonical key or private name.

`&&=` writes when the old value is truthy. `||=` writes when it is falsy.
`??=` writes when it is null or undefined. Truthiness here does not invoke
guest coercion. The skipped arm returns the old value without testing
write eligibility, getting a setter or evaluating the RHS.
The write arm evaluates the RHS once, performs the ordinary strict write,
and returns the assigned value. Any abrupt completion stops that arm.
For private methods and getter-only accessors the skipped arm can
succeed, and the write arm reports the inherited TypeError.

NamedEvaluation for an anonymous RHS applies only to identifier references
under the inherited name rule. Member, super and private assignments
perform ordinary RHS evaluation without inferring names from properties.
Short-circuited RHS expressions do not allocate a callable or class.

Both boolean tests and the nullish test consume only the saved old Value.
Logical assignment associates to the right. A nested RHS can hold an outer
reference and create its own independent reference.
