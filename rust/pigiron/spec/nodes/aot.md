---
id: aot
kind: behaviour
depends: [language]
---

# Ahead-of-time compilation and executable artifacts

## Contract

PigIron translates a strict source unit into a versioned executable artifact before guest execution.
A compiler resolves source semantics and produces portable code and metadata.
An artifact decoder and verifier derive a verified program from bytes.
The VM accepts verified programs and the runtime supplies the compartment, endowments, resource
budgets, and guest values.
Compiled function bodies may be instantiated during execution by pairing verified code with a
guest lexical environment.

An executable artifact carries code plus the metadata required to validate and execute it.
It carries no ambient authority or live guest heap.
An artifact is the static half of restart.
The persistence contract owns the dynamic half, including heap identities, lexical binding cells,
and the association of a callable with a specific code entry.
Such associations must survive a fresh process under the supported compatibility policy.

The release has one profile for strict ECMAScript 2025 Script with standard built-ins
subject to the documented Hardened JavaScript boundaries.
Independent proofs cover compile, serialize, load, verify and execute. They also cover
restored closures that share a verified function body and retain separate or shared
environments as appropriate.
Later profiles can extend instruction sets and linkage, with explicit compatibility gates.
The graph method comes from the `specgraph-method` source record.
The [literal artifact slice](../registries/aot-literal-slice.md) fixes the wire layouts,
opcodes, admission fixture and verifier rules for the first executable proof.
Its scope is a decimal digit expression statement.

The following declaration describes the logical reference used to reattach guest callables.
Its canonical encoding and field representations are subject to the artifact decision.

```ts
export interface CallableCodeReference {
  readonly artifactIdentity: string;
  readonly callableEntry: string;
}
```

## Requirements

- **AOT-LOWERING-1** — Perform complete source admission and early-error checking before
  publishing executable output.
  Lower admitted behavior to machine-independent instructions with explicit program structure,
  including stable artifact-local function identities and the binding and control-flow information
  the VM needs.
  Under a fixed compiler release, profile, and compile options, identical source input produces
  identical artifact bytes.
- **AOT-EXECUTION-1** — Permit execution and restored invocation only against immutable verified
  code.
  Loading, invoking, resuming, or restoring an executable artifact requires no source compiler,
  dynamic parser, source retrieval, or fallback code generation.
  Any trusted source-compilation entry point is a distinct, explicit boundary.
  Metered runtime compilation from guest strings is outside the first profile.
  If the runtime exposes a source-string evaluation interface, look up an already verified
  artifact by exact source and compilation context in the compartment's authorized admission
  table. Resolve and verify its bytes before execution if code is still cold.
  In `strict-core-v1`, a trusted compiler must establish the source-to-artifact mapping for the
  exact source and context, and the target compartment must receive a separate grant.
  A runtime-only process may restore and use committed grants without the compiler.
  Reject an unknown source before evaluating guest code.
- **AOT-FORMAT-1** — Define a portable canonical byte format with a magic identifier, format
  version, language profile and required feature information, bounded sections, and artifact-local
  code and constant indexes as applicable.
  Specify byte order, integer widths or unique variable-width encodings, string encoding and
  representable repertoire, number encodings including signed zero, ordering, and treatment of
  reserved fields.
  Canonical artifacts round-trip byte-for-byte.
  Decoding rejects truncation, excess bytes, ambiguous encodings, unsupported features, and
  incompatible versions.
- **AOT-VERIFY-1** — Treat incoming bytes as untrusted and enforce allocation, nesting, and
  verifier work bounds.
  Validate headers, lengths, section boundaries, constant and function indexes, instruction
  boundaries and operand domains before publication.
  Verify all executable entries for control-flow, operand states at joins, call and return
  discipline, lexical or capture references, and any exception-handler ranges and entry states.
  A callable created by verified code must bind only the enclosing environment and capture slots
  allowed by its entry, including their binding kinds.
  Define the policy for unreachable instructions and ensure no unchecked instruction becomes
  executable.
  Check each resumable entry and suspension point for admissible frame, live operand, handler,
  and pending completion state.
  Leave dynamic JavaScript checks to runtime semantics, such as an access hitting a temporal
  dead zone or a call receiving a non-callable value.
- **AOT-LINK-1** — Bind code references at load or restore through the exact artifact identity
  and artifact-local callable entry, using integrity and compatibility checks specified by the
  loader contract.
  Imports, intrinsic references, and endowments, where admitted, resolve through the declared
  runtime interface for the compartment.
  Names or indexes alone convey no authority.
- **AOT-RESTART-1** — Expose a restart interface that can restore callable code and guest
  environment references independently.
  A callable's persisted code reference resolves to a verified compatible entry with the matching
  capture layout before becoming callable.
  Preserve the topology and state of captured cells, including aliasing between closures, and
  reject missing, corrupt, or mismatched artifacts before any invocation of the affected
  callable.
  A saved continuation must bind its exact artifact, entry and verified execution point and
  match the verifier's live frame, scope, operand, handler and pending completion state
  at that point. It must retain the original compartment and Promise references.
  A committed quiescent checkpoint can contain suspended continuations. A private capture
  of runnable state is governed by the [heap contract](heap.md).
  Lazy code resolution may defer these checks until first use.
  Reopening with an unread corrupt or missing artifact may succeed.
  A failed resolution exposes no newly linked entry, executes no affected code, and publishes
  no partial restored state.
- **AOT-GATES-1** — Gate publication on source admission and lowering, load on decoding,
  verification, and compatibility, and execution on successful linkage and runtime resource
  setup.
  Failure before execution has no guest evaluation side effects and publishes no callable
  program or partially restored state.
  Resource exhaustion during admitted execution follows the runtime budget contract.

## Vectors

| Requirement | Setup | Observable result |
| --- | --- | --- |
| AOT-LOWERING-1 | Compile `function f(x) { return x * 2; } f(21);` twice with the same profile and options. Compile a variant with `let duplicate; let duplicate;` appended. | The successful bytes match and the executable returns `42`. The early error prevents publication in the failing case. |
| AOT-EXECUTION-1 | Build an artifact for the preceding function in one process. Execute it offline in a fresh loader-and-VM process with the source and compiler unavailable. | The result is `42`. Instrumented compiler and source-reader entry points are unused. |
| AOT-EXECUTION-1 | Request source-string evaluation with a pre-admitted source string, then request it with a one-character variant absent from the admission table. | The exact string executes the admitted artifact. The variant fails before evaluation and invokes no compiler. |
| AOT-EXECUTION-1 | Present verified code that returns `2`, with the header source digest copied from an artifact for `1;`, and attempt to admit it for `1;`. Also attempt to admit the genuine mapping to a compartment without a grant. | Admission rejects the forged mapping even though the raw artifact passes structural verification. The genuine mapping remains unavailable to the ungranted target. |
| AOT-EXECUTION-1 | Load verified code with a matching source digest and an external attestation, but without a compiler-established binding. Then independently restore a committed compiler-established binding with a grant in a process with no compiler. | The first attempt rejects admission. The restored grant permits the exact script in its target compartment. |
| AOT-FORMAT-1 | Round-trip a golden artifact covering numeric `-0` and exact UTF-16 code units, including a lone surrogate. Independently change the magic, change the version to an unsupported value, truncate the final section, append a byte, and encode a reserved field incorrectly. | The unmodified bytes round-trip exactly, and dividing `1` by the decoded negative-zero constant yields negative infinity. Every malformed variant is rejected at load. |
| AOT-VERIFY-1 | Test separate fixtures for a jump inside an instruction, inconsistent operand state at a join, invalid capture index, closure creation with an in-range capture index from the wrong lexical scope, out-of-bounds section length, and verifier input beyond the stated work limit. | Each fixture fails before yielding verified code, within the published resource bounds. |
| AOT-LINK-1 | Load a script with an endowment reference in two compartments that supply distinct values under the same name. Try to restore a callable with an artifact differing from the artifact identified by its persisted reference. | Each compartment resolves its own value. The mismatched callable fails to link. |
| AOT-RESTART-1 | Create two counters from the same compiled factory. Each counter returns an increment closure and a read closure over one cell. Increment the first counter to `1`, persist both, and restore in a fresh process with only artifacts and persisted state. Repeat with a missing artifact and with an incompatible capture layout. | After restore the first read yields `1`, its increment and next read yield `2`, and the other counter still reads `0`. Both negative cases fail resolution before invoking the affected callable. |
| AOT-RESTART-1 | Reopen a valid snapshot with a cold closure artifact corrupted and a separately valid, unrelated executable. Under lazy resolution, exercise the unrelated executable, then attempt to invoke the cold closure. | Reopen and unrelated execution can succeed. The cold closure fails at resolution and exposes no newly linked entry, executes no affected code, and publishes no partial restored state. |
| AOT-RESTART-1 | Suspend an async function in an admitted artifact while it awaits a retained pending Promise. Reopen offline and settle it, then repeat with a continuation whose resume location or operand layout is invalid. | The valid continuation resumes in the original lexical environment and settles its original result Promise. The invalid continuation fails verification before executing affected code. |
| AOT-GATES-1 | Put an observable global property write at the beginning of a valid script, then separately add an excluded construct at the end, corrupt the executable format, and withhold a required compartment grant. | Every failure precedes evaluation of the write. The failed gate publishes no callable handle or partially restored state. |

## Decisions

- [aot-artifact](../decisions/aot-artifact.md) tracks the initial encoding, identities,
  validation limits, and compatibility rules.

## Open questions

- What wire encoding, integrity mechanism, limits, and compatibility window will the first
  executable loader commit to? See [aot-artifact](../decisions/aot-artifact.md).
- Which continuation layouts and state rules will the version 1 verifier registry encode?

The [portable Script encoding](../registries/script-wire.md) assigns the extended opcode
set and its verifier and storage obligations.
