---
id: native-explicit-root-throw
kind: registry
target: rust
depends: [native-authorized-child-consumer, native-verified-artifact]
affects: [IH-AOT-RESTORE-1, IH-DLV-STAGE-1, IH-DLV-IDENTITY-1]
---

# Native explicit root throw trial

This packet freezes the first trial for the
[reviewed root throw vector](native-authorized-child-consumer.md#explicit-root-throw-admission).
Artifact profile 6 retains the combined envelope and metadata schema, using its own
profile identifier and source digest domain.
It applies only to trusted strict Script roots.
The mapped-child catalog continues to use profile 5.
Historical artifact verification and history selection stay pinned to their existing
entry points and profile fingerprints.

## Offline compiler observations

The trial's UTF-16LE offline producer invocation is
`ih_aot_rooted_compile --combined-root-throw INPUT.utf16le OUTPUT.aot`.
The default and existing producer modes retain their existing profile identifiers.

The inputs below use `compile_atoms_goal(source, Goal::Script, true)` on the Rust compiler.

| Source | Code in decimal bytes |
| --- | --- |
| `throw 93;` | `12 0 114 93 215 169` |
| `1; throw 93;` | `12 0 114 1 187 114 93 215 169` |
| `let x = 93; throw x;` | `12 0 158 1 134 1 0 114 93 122 1 146 92 1 215 169` |
| `let x = 93; { let y = x; throw y; }` | `12 0 158 2 134 1 0 114 93 122 1 146 134 2 0 92 1 122 2 146 92 2 215 226 1 169` |

In these sequences, `12 0` is the strict Script prologue, `114 93` is
`INTEGER_1 93`, `215` is `THROW`, and `169` is the unreachable Script `RETURN`.
The literal source has an empty symbol atom (`1 0`).
The lexical block source has an additional unreachable `UNWIND_1 1` before `RETURN`.
That form is outside this trial.

The following source produces 186 code bytes, with the four-byte suffix `114 93 215 169`.

```js
globalThis.explicitThrowMarker = 40;
Promise.resolve().then(() => emit(new Uint8Array([explicitThrowMarker + 1])));
Promise.resolve().then(() => emit(new Uint8Array([explicitThrowMarker + 2])));
throw 93;
```

Whitespace is immaterial to this observed code atom.
The compiler also retains trailing statements after a throw, for example
`throw 93; emit(new Uint8Array([9]));`.
That form has instructions between `THROW` and `RETURN` and must be refused.

## Admission and controls

The profile-6 verifier accepts a reachable root `THROW` with exactly one abstract
Value, no pending linker state or assignment, no open handler, and no pending branch
or join at the instruction.
It validates the entire unreachable epilogue as a single `RETURN`, charging for
the instruction check and the exceptional edge.
Verification remains distinct from authorization against the trusted exact source,
artifact identity and root entry zero.
This trial uses existing interpreter throw and delivery paths.

| Control | Expected |
| --- | --- |
| Strict literal, expression statement before throw, outer lexical binding, FIFO prefix | Admit under profile 6 |
| Same terminal throw code in a profile-5 envelope | Malformed |
| An envelope presented to the other profile's reader, in either direction | Profile refusal |
| Missing value, extra value, or truncated operand before throw | Malformed |
| Missing return, wrong return opcode, extra trailing bytes, or lexical unwind suffix | Malformed |
| Branch targeting throw, its operand-producing instruction's interior, or the trailer | Malformed |
| Nested-function or active-handler throw outside the already checked synthetic patterns | Malformed |
| Claimed metadata differs from reconstructed metadata | Malformed |
| Wrong source units, root context, artifact identity or entry | Authority refusal |
| Profile-6 artifact presented as a mapped child | Profile refusal |
| Historical mapped child grant with a forged artifact identity | Authority refusal |
