---
id: script-instructions
kind: registry
affects: [AOT-LOWERING-1, LANG-BINDINGS-1, LANG-OBJECTS-1, LANG-COMPLETION-1]
---

# Script lowering milestone

The trusted source compiler emits a private sequence of Script instructions.
An instruction index is a zero-based index into that sequence.
This registry describes the typed compiler-to-runtime interface.
The literal artifact retains its existing portable encoding and verified loader.

The Script entry begins with a declaration table for the persistent global lexical
environment. Each nested lexical scope begins with its declaration table and ends with
a scope exit. Declaration tables allocate uninitialized mutable or immutable cells.
Name instructions resolve dynamically from the innermost scope out to the compartment
global record. Initialization and assignment consume one value and leave the same value
on the stack. Initialization targets the current scope. A bare identifier in a typeof
expression uses name resolution that returns the string undefined for an unresolved name.

Object and array allocation push a fresh receiver. Array allocation takes its length
and creates holes at all indices. Definition consumes a receiver and value and leaves
the receiver. Property read consumes receiver and key. Property assignment consumes
receiver, key and value and yields the value. Property reads and writes convert the
key at the point of access. A simple assignment evaluates its value before conversion.
Compound assignment converts the original key independently for the read and write.
The Key instruction explicitly converts one value to a property key.
A call consumes receiver, callee and arguments in that order from the bottom of its
operand group. Construction consumes callee and arguments. Each yields a value.
Unused expression results are popped. Dup and Dup2 copy the top one or two operands
in order. Conditional branches consume a condition. All branches target an instruction
boundary in the same script.

Script completion starts empty. An expression statement replaces it with the popped
result. PushCompletion saves the current completion and starts an empty one.
MergeCompletion uses the inner completion when present and otherwise restores the saved
one. ResetCompletion establishes a present undefined value. A normal Script return
requires an empty operand stack and no saved completions and returns the current
completion, with undefined as the default.

This milestone bounds the source by bytes, the nesting of recursively parsed constructs,
and the number of tokens. It admits Script lexical declarations with simple names,
expression statements and empty statements, blocks, if/else and loops described below. Expressions
include primitive literals, simple names and this, member access, calls and construction,
simple and arithmetic compound assignment, conditional, unary arithmetic and logical
operators, arithmetic and relational operators, equality, short-circuit conjunction
and disjunction, and ordinary object and array literals. Other language forms require
additional parser, early error, lowering, and runtime work before admission.

## Guest function entries

The Script entry has index zero. Functions have positive indices assigned in source
lexical preorder. Each function carries its ordered formal parameter names and a
separate instruction body. Function parameters have distinct names, initialized
mutable cells, and an environment inside the captured environment and outside the
local lexical declaration scope. A guest function call binds its incoming receiver
as strict this. MakeFunction creates a fresh guest function identity with the
specified code entry, active lexical environment, and home compartment. A call and
any later restore resolve the same artifact identity and function entry.

Function declarations are instantiated in the relevant statement-list prologue.
Script declarations establish a global object binding. Block and function-body
declarations initialize mutable bindings in that statement list's environment.
ReturnFunction consumes one value, exits the entire function frame, and returns the
value to its caller. Fallthrough is lowered to returning undefined. The compiler
parses unreachable source for syntax and declarations and omits its executable
instructions. Independent function bodies remain available to the verifier.

Admitted forms include ordinary declarations, anonymous function expressions,
simple unique parameter lists, and return. Named function expressions, arrows,
defaults, destructuring, generators, and async functions are outside this milestone.
Classic for with a mutable lexical head copies the current loop bindings into fresh
cells before the first test and before each update. Closures retain the cells from
their own iteration. While, do/while and classic for execute their tests and bodies
in source order. Labels, abrupt loop control, and iterable loop heads are deferred.
