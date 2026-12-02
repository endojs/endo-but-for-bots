---
id: aot-artifact
kind: decision
status: decided
affects:
  - LANG-PROFILE-1
  - LANG-MAP-1
  - LANG-ARRAY-1
  - LANG-BINARY-1
  - LANG-ASYNC-1
  - AOT-LOWERING-1
  - AOT-EXECUTION-1
  - AOT-FORMAT-1
  - AOT-VERIFY-1
  - AOT-LINK-1
  - AOT-RESTART-1
  - AOT-GATES-1
---

# Executable artifact and compatibility policy

## Decision

The release targets strict ECMAScript 2025 Script and its standard library by default,
with the deterministic Hardened JavaScript boundaries in the realm decision.
Source is compiled ahead of time to portable bytecode.
The encoding assignments and verifier ceilings are draft engineering choices.

### Envelope and verification

Propose a fixed-schema portable binary envelope for the first strict script profile.
The wire version identifies the instruction set and schema.
Profile `1` names `strict-core-v1`, the strict ECMAScript 2025 Script release profile.

All multibyte fields are unsigned, fixed-width, and little-endian unless specified.
The 56-byte header consists of these fields, in order.

| Offset | Bytes | Field | Version 1 value |
| --- | --- | --- | --- |
| 0 | 8 | Magic | Hex `50 49 47 49 52 4f 4e 00` |
| 8 | 2 | Wire version | `1` |
| 10 | 2 | Language profile | `1` |
| 12 | 2 | Compilation goal | `1` for strict Script |
| 14 | 2 | Reserved | `0` |
| 16 | 4 | Required features | `0` for the base profile |
| 20 | 4 | Body byte length | Exact number of bytes after the header |
| 24 | 32 | Source digest | SHA-256, raw digest bytes |

The body contains, in order, constant, function, import, and code sections.
Each section begins with a four-byte byte length for the following payload.
Constant, function, and import payloads start with a four-byte record count and contain exactly
that many records.
The function table starts with the script entry at index zero.
Function records carry the code range, arity, local and capture layout, and exception table.
All code ranges are nonempty, contiguous, and ordered by function index.
A capture descriptor identifies either an enclosing lexical slot or an enclosing capture index.
The import table identifies only explicit host linkage requests and uses ascending UTF-16 code-unit
order for unique names.
A baseline program whose dependencies are all dynamic compartment lookups has an empty table.
The code section holds the concatenated function bodies, with branch operands referencing
instruction boundaries within their own body.
Per-version instruction and metadata registries must assign exact discriminants and operand
layouts before the first golden artifact is accepted.
Version 1 carries no source text, timestamps, host paths, live data, or optional sections.
For compiled guest functions the ECMAScript host hook `HostHasSourceTextAvailable`
returns false. Function stringification uses the standard NativeFunction form with
stable engine text before and after restore.
The [literal artifact slice](../registries/aot-literal-slice.md) assigns the initial
opcodes and metadata layouts and supplies a byte-exact fixture.

Represent strings by a four-byte UTF-16 code-unit count followed by exact UTF-16LE code units.
Use eight-byte IEEE 754 binary64 little-endian for number constants.
Preserve signed zero and infinities, and use only `0x7ff8000000000000` for a NaN constant.
Use one encoding per constant, intern constants by encoded value, and order them by ascending
lexicographic encoding.
Use stable lexical preorder for function entries and deterministic lowering for code and locals.
Reject every unassigned discriminant, nonzero reserved field, and trailing byte.
For example, the Number payload for negative zero is `00 00 00 00 00 00 00 80`.
The String payload for one isolated high surrogate is `01 00 00 00 00 d8`.

Compute the source digest over the ASCII domain string `pigiron-source-v1` followed by a
zero byte, the two-byte profile, the two-byte goal, a four-byte source code-unit count, and
the UTF-16LE code units.
Version 1 has no execution-affecting compiler options outside profile and goal.
Do not normalize line endings, code units, or Unicode.
Unsupported source forms fail admission before their digest can authorize evaluation.
For example, a source with CRLF and its LF variant have independent admission identities.
For version 1, trust only source-to-artifact bindings established by the trusted compiler for
the exact source context.
Check that the established binding matches the computed source digest and verified artifact
identity.
The header source digest alone can be copied into unrelated executable bytes.
Require a separate grant for the target compartment.
Restore committed grants in a runtime-only process without repeating source compilation.
Compute the artifact identity as lowercase hex SHA-256 of the entire canonical artifact byte
sequence, including its header.
A digest binds bytes to a reference; granting permission to execute that reference is a separate
compartment policy.

The version 1 verifier checks each function from its entry, including exceptional successors.
Reject unreachable instructions after graph traversal.
Validate each member of the function table independently, including function bodies with no
statically reachable invocation.
Lower admitted source with unreachable statements without emitting unreachable instructions.
Preserve their ECMAScript early errors and declaration instantiation effects.
Reject reachable fallthrough beyond the function, invalid frame or capture indexes, incompatible
join states, and exception handler metadata that could bypass the declared stack or scope depth.
Use checked lengths and charge decoding and verification before allocation or state expansion.

Propose these initial upper bounds.

| Resource | Limit |
| --- | ---: |
| Source code units | 262,144 |
| Source grammar nesting | 64 |
| Artifact bytes | 1,048,576 |
| Constants | 8,192 |
| Function entries including script | 1,024 |
| Imports | 1,024 |
| Instructions per artifact | 65,536 |
| Parameters, locals, captures, or operand stack slots per function, each | 1,024 |
| Exception handler records per function | 256 |
| Abstract verifier work units per artifact | 4,194,304 |

Charge a work unit for each decoded record or instruction, successor or exception edge examined,
and abstract slot read, write, or comparison.
Charge operations in bulk by their item count when applicable.
These are profile ceilings; a deployment may impose smaller limits and must report a limit
failure distinctly from malformed code.
Runtime fuel, heap, and call-depth budgets are separate.

A version 1 runtime directly loads the exact version, goal, and profile tuple it implements.
A future reader may support several tuples as separate decoders and verifiers.
A reader rejects unknown tuples and incompatible required features, including during restore.
Restore requires the exact artifact digest, callable entry, and capture layout.
Migration to different bytes requires an explicit trusted migration and mapping of affected
persisted callable identities and environments, followed by verification before publication.
Restore both inactive closures and live continuations at supported snapshot boundaries.
It permits point-loaded code resolution at first use.
A corrupt cold artifact can remain unexamined during reopen.
Resolving it fails before an executable entry becomes available and before running code.
Persist suspended continuations with exact artifact, entry, and verified resume point, plus
live operands, frames, environment and handler state, pending completions and result Promise.
Validate each continuation against the verifier's expected state before resuming it.
The execution and snapshot contracts govern when a snapshot can be taken.

### Release profile and implementation milestones

Implement the ECMAScript 2025 Script goal under strict semantics for the entire unit.
This includes automatic semicolon insertion, full identifier and string syntax, destructuring,
arrow functions, classes, generators, iterators, `for…of`, and ordinary strict `arguments`
semantics.
Use the edition's standard built-in objects and methods with their normal conversions,
argument and iterator ordering, descriptors, constructor and species behavior, error types,
and return values.
This includes primitive wrappers, Symbols and their registry, BigInt, ordinary regular
expressions, Map iterable construction and iteration, Promises including combinators,
and standard unshared ArrayBuffer and typed-array operations.
The [realm decision](realm-capabilities.md) specifies the deterministic and authority
boundaries.
Modules, dynamic import, guest runtime source compilation and additional hosts are deferred.
Reject a request for the Module goal and a Script containing a dynamic import expression
before publishing artifacts.
Apply strict syntax and early-error checks under the requested supported Script goal.
A static import or export declaration in a Script therefore fails syntax checking.

The [literal artifact slice](../registries/aot-literal-slice.md) is the first
implementation milestone.
Subsequent milestones may implement selected families such as closures, ordinary descriptors,
native Map point operations, arrays, byte views and Promise continuations.
A missing family during a milestone remains tracked release work.
Every enabled standard operation follows its specified semantics from the point it is
enabled.
The Test262 conformance record tracks applicable coverage and documented boundary behavior.

## Alternatives

- Admit mappings established by a separate attestation authority in a later version.
  Define the trust roots and bind each attestation to the exact source context and verified
  artifact identity before granting it to any compartment.
- Use a general-purpose container with an independently specified canonical encoding.
  This offers tooling reuse and requires separate proof that encoding uniqueness, memory limits,
  and instruction verification remain enforceable.
- Permit and validate unreachable instructions.
  This changes canonical expectations for lowering and requires a rule for operand-state analysis
  at disconnected instruction ranges.
- Bind persisted callables to logical names with a versioned resolver.
  This supports indirect version selection and requires an additional invariant proving that the
  resolver selects the exact capture and invocation semantics intended by the persisted state.

## Acceptance evidence

Provide byte-exact golden artifacts, the complete opcode and operand registry, and a rejection
corpus including bad lengths, noncanonical encodings, invalid control-flow targets, and
incompatible versions.
Demonstrate compile determinism across supported targets, load without source, and restoration
of shared closure cells from a fresh process.
Show that unsupported profile features, missing artifacts, and incompatible captures fail at
their respective gates.

## Sources

- ecma262
- ecma262-map
- hardenedjs
- specgraph-method
