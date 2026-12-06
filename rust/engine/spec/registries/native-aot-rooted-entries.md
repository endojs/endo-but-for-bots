---
id: native-aot-rooted-entries
kind: registry
target: rust
depends: [native-verified-artifact, native-compartment-restart]
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-AUTHORITY-1, IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FUEL-1]
---

# Rooted strict Script trial profile

Use envelope version 1, profile 3, goal 1 and the source context from the
[trial packet](native-aot-trial-packet.md).
Apply the canonical source and artifact identities, symbol atom, record encoding and
resource ceilings from that packet.
Profile 2 retains its straight-line numeric closure rules.
Profile 3 admits the ordinary compiler's rooted seed and invocation family for the
[closure restart gate](native-aot-closure-restart.md).
Trusted root Scripts use context 2.
Child-mapped Scripts use context 1 and the pregrants in the [child delivery registry](native-aot-child-delivery.md).
The source digest includes the context in both cases.
The verifier establishes executable structure, including legal use of internal stack values.
It permits ordinary runtime errors for unknown guest values and runtime authority remains
with the locked compiler-free root.
Ordinary calls, variable and property operations, and coercions use the engine's metered
delivery and its runtime limits.
The verifier assigns no static execution count to a dynamically selected callee.

## Instruction and entry ownership

Every entry begins with BEGIN_STRICT.
Its byte operand is the declared arity, zero for Script entry zero.
RESERVE_1 immediately after BEGIN_STRICT bounds the live scope.
An optional Script-level EVAL_ENVIRONMENT hoists the initialized locals, clears the scope,
and permits a new RESERVE_1 immediately afterward.
Require an empty operand stack, no open branch, at least one initialized local,
and no previous hoist or established result.
Without RESERVE_1 the scope capacity is zero.
Script ends with RETURN and an arrow body ends with END_ARROW, exactly at its entry end.
Each normal exit has an empty operand stack and a result established by SET_RESULT.
No branch, call marker, or internal operand can substitute for an entry delimiter.

FUNCTION has a two-byte symbol ID and can use the reserved ID zero.
It pushes a pending function and must be followed by CODE_1.
CODE_1 gives an unsigned byte length and owns the inline, nonempty child.
The parent resumes at the first byte after the child.
Require a successor in the parent, FUNCTION_ENVIRONMENT, then zero or more STORE_1
instructions followed by POP.
FUNCTION_ENVIRONMENT pushes an internal environment over the pending function.
STORE_1 appends an initialized cell reference from the active enclosing scope.
POP removes the environment and yields the constructed ordinary function value.
Verify each inline child, including uncalled entries.
Starts and intervals are in physical preorder and parent records precede the children.

RETRIEVE_1 imports the exact nonzero capture count before any scope declaration or
ordinary operand and after the optional RESERVE_1.
A capture names the immediate parent's zero-based local or imported-capture ordinal.
Imports preserve the actual shared cell reference.
Metadata contains entry starts and exclusive ends, lexical parents, counts of owned slots,
imported slots and maximum operands, and ordered capture descriptors.
Owned slots include a parameter's declared local and an anonymous temporary.
Include internal construction and call markers in maximum operand depth.
Handler and suspend counts and first-handler fields are zero.
Compare the complete decoded and reconstructed tables exactly.

## Stack and lexical transfers

Use the existing instruction width and operand encoding.
Widths below include the opcode and immediates.
Ordinary values include Numbers, strings, objects, functions and undefined.
A value fetched from a binding or property need not have a statically known type.
Internal variable references, property keys, call markers and construction markers have
separate categories that cannot escape as guest values.

| Opcodes | Width | Checked transfer |
| --- | ---: | --- |
| BEGIN_STRICT, RESERVE_1, CODE_1, RETRIEVE_1, STORE_1 | 2 | Entry, scope and construction rules above |
| FUNCTION | 3 | Name ID and construction rules above |
| FUNCTION_ENVIRONMENT, RETURN, END_ARROW | 1 | Construction and termination rules above |
| ARGUMENT | 2 | Zero-based byte index below declared arity, push ordinary value |
| NEW_LOCAL, NEW_CLOSURE | 3 | Valid nonzero name ID, append an uninitialized local or cell to live scope |
| NEW_TEMPORARY | 1 | Append an anonymous initialized temporary scope slot |
| UNWIND_1 | 2 | Remove a nonzero number of trailing temporaries only |
| VAR_LOCAL_1, CONST_LOCAL_1 | 2 | Initialize once from ordinary stack top, preserve top |
| SET_LOCAL_1 | 2 | Update an anonymous temporary from ordinary stack top, preserve top |
| GET_LOCAL_1 | 2 | Read an initialized local, push ordinary value |
| LET_CLOSURE_1 | 2 | Initialize an owned cell once from ordinary stack top, preserve top |
| GET_CLOSURE_1 | 2 | Read an initialized owned or imported cell, push ordinary value |
| SET_CLOSURE_1, PULL_CLOSURE_1 | 2 | Update an initialized owned or imported cell from ordinary stack top, PULL consumes top |
| UNDEFINED, OBJECT | 1 | Push ordinary value |
| INTEGER_1 | 2 | Push signed byte Number |
| STRING_1 | 2 plus length | Unsigned byte length including the terminator, admit non-NUL ASCII text followed by exactly one NUL |
| ADD, MULTIPLY, STRICT_EQUAL, STRICT_NOT_EQUAL | 1 | Consume two ordinary values and push their ordinary result |
| INCREMENT | 1 | Replace ordinary top with its ordinary result |
| POP, DUB, SET_RESULT | 1 | Discard, copy, or set result from ordinary top, except for the construction POP above |
| EVAL_REFERENCE, GET_VARIABLE, GET_THIS_VARIABLE | 3 | Nonzero symbol ID, produce a private tagged reference, then consume it with the same ID to load an ordinary value |
| EVAL_ENVIRONMENT | 1 | Hoist initialized Script locals and clear the scope |
| SET_VARIABLE | 3 | Consume an ordinary value and the matching private reference, push the assigned value |
| GET_PROPERTY | 3 | Nonzero symbol ID, consume base and push ordinary value |
| SET_PROPERTY | 3 | Nonzero symbol ID, consume base and value and push the assigned value |
| AT_2 | 1 | Replace ordinary key between base and value with an internal property key |
| SET_PROPERTY_AT | 1 | Consume ordinary base, internal key and ordinary value, push assigned value |
| NEW_PROPERTY | 5 | Nonzero symbol ID, INTEGER_1 marker byte and either zero flags or the function-name inference flag, consume base and value |
| CALL | 1 | Require ordinary receiver and function, append result and frame markers |
| NEW | 1 | Replace ordinary constructor with construct receiver, constructor, result and frame markers |
| RUN_1 | 2 | Consume the frame quartet and the stated count of ordinary arguments, push ordinary result |
| BRANCH_1, BRANCH_ELSE_1 | 2 | Forward signed-byte displacement from following instruction, BRANCH_ELSE also consumes ordinary test |

Scope indices are one-based and address live slots.
Require the appropriate kind for every read, initialization and update.
Before using compact symbol operands validate against the atom.
A binding load immediately follows EVAL_REFERENCE.
An assignment may evaluate its right-hand side above a private reference before SET_VARIABLE.
The target symbol must match in both cases.
Before GET_THIS_VARIABLE the operand beneath the private reference must be an ordinary
receiver, which the VM can revise when resolving a call binding.
Only a complete call quartet can be consumed by RUN_1.
Frame markers cannot be duplicated, assigned, passed as arguments or used in arithmetic.
Only forward branches are admitted.
Branch targets must start a parent instruction and cannot land in inline child code,
another instruction's bytes or a pending construction or reference sequence.
Check both conditional successors, consume the test once, and require exact agreement in
operand categories, live scope kinds, initialization, and result readiness at joins.
Every instruction needs a reachable state in its entry.
Ordinary values are merged as ordinary values regardless of dynamic type.
Keep code construction and scope geometry out of open branch arms for the trial.
Cap lexical analysis depth at 32 entries including the root.
A forward branch can span at most 127 bytes, which also bounds open branch edges.
Apply existing per-entry operand and scope caps and account for decoder, verifier and join
work and intermediate storage under the packet's bounds.

Qualify exact ordinary seed and invocation through separate fresh producer and loader
processes.
The independent ordinary disassembly gives these entry controls.

| Script | Start | End | Parent | Owned slots | Captures | Maximum operands | First capture |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Seed root | 0 | 215 | 65535 | 1 | 0 | 6 | 0 |
| Factory | 26 | 139 | 0 | 5 | 0 | 3 | 0 |
| Mutator | 57 | 74 | 1 | 0 | 1 | 2 | 0 |
| Reader | 86 | 106 | 1 | 0 | 1 | 2 | 1 |
| Invocation root | 0 | 366 | 65535 | 7 | 0 | 6 | 0 |

Each seed capture names factory entry 1, local ordinal 1.
The invocation has an empty capture table.

In addition to the restart witness, exercise a branch into an operand, mismatched stack
at a join, malformed call frame, incorrect capture source and a child range ending
inside a nested operand.
Require each refusal before dispatch.
