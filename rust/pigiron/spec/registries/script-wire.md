# Portable Script instruction stream

The [base artifact header](../decisions/aot-artifact.md) and four framed sections also encode
the [Script instructions](script-instructions.md). Required feature bit zero (value 1)
identifies this extension. The literal artifact keeps its original feature mask and bytes.
Source identities use the same domain, profile, goal, code-unit count and unmodified UTF-16LE.
The trusted compiler establishes the source binding. Readers accept only supported tuples.
The code store addresses the complete artifact by its SHA-256 digest.

The constant section holds sorted unique encoded constants. Number tag 1 has eight payload
bytes. String tag 2 has a u32 length followed by UTF-16LE. String constants can contain any
code units. Name operands must decode to a valid binding identifier. The function and import
sections use the single Script entry layout from the literal registry, empty imports, offset
zero, actual code length and actual maximum operand-stack depth. All other fields are zero.
All counts, indices and absolute code-section jump byte offsets are little-endian u32.
Compiler lowering uses instruction indices; serialization and verification translate these
to and from byte offsets at instruction boundaries.

| Hex opcode | Operands and instruction |
| --- | --- |
| 01 | Constant index, push Number or String |
| 10–15 | Undefined, null, false, true, this, leave scope |
| 16 | Enter scope, binding count, then name constant index and mutability byte (0/1) for each binding |
| 17–1a | Load, resolve typeof, initialize, store, each with a name constant index |
| 1b–20 | Object, array with u32 length, key, get, set, define with string constant index |
| 21–23 | Dup, dup2, pop |
| 24 | Unary with u8 discriminator in order Not, Plus, Minus, Void, Typeof |
| 25 | Binary with u8 discriminator in order Add, Subtract, Multiply, Divide, Remainder, Less, LessEqual, Greater, GreaterEqual, StrictEqual, StrictNotEqual, Equal, NotEqual |
| 26–28 | Jump, jump if false, jump if true, each with a target offset |
| 29–2a | Call, construct, each with u32 argument count |
| 2b–2f | Push completion, merge completion, reset completion, set completion, return Script completion |

Verify all reachable control-flow edges before allowing execution. Each join agrees in
operand depth, saved completion depth and lexical environment. A function entry creates its
global scope once; a return requires that scope, zero operand depth and zero saved completions.
A branch may not reenter the function entry or move between different lexical environments.
Duplicate names in a scope, unused constants, noncanonical values, invalid operands, trailing
data and fallthrough past the end fail verification. Bound artifact size, instruction,
constant, stack and binding counts as in the base document. A separate one-million-code-unit
limit on decoded string operands bounds expansion of repeated constant references.

The embedding may install trusted compiler output into a source-specific admission in a
compartment. Persist code and the grant in the same transaction. A later delivery can
resolve the grant by source digest and verify its referenced artifact without compilation.
An ungranted source cannot dispatch. A missing or inconsistent artifact behind a grant is an
engine/storage failure. Code produced by one compartment grants no authority over another.

The closure extension uses opcodes 30 hex (make closure with u32 function index, starting at
one), 31 hex (return function value), and 32 hex (declare Script-global function with a name
constant index). Function index zero always denotes the entry Script. A function record's
arity is followed, after the fixed 20-byte record, by one u32 string constant index for each
strict parameter name in source order. Parameters are unique binding names. Functions have
contiguous, nonempty ranges in the single code section; a jump offset is relative to its own
function. Each function starts with a declaration scope and is verified independently.
ReturnFunction consumes one value and unwinds that activation's local scopes and statement
completion records. Persist each closure's artifact identity, function index, home compartment
and environment identities. Its execution capability comes from the existing reference.

The [Promise extension](script-promises.md) assigns a separate profile and feature mask
for explicit throws and member deletion.
It defines the additional instructions and the compatibility checks for calling retained
closures in a Promise-enabled isolate.
The [async extension](script-async.md) adds a verified suspension point and the function
metadata needed to validate a saved activation before resumption.
The [arrow extension](script-arrows.md) assigns the bindings profile function-kind flag
and reuses the existing closure, call and return instructions.
