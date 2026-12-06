---
id: native-aot-root-driver-values
kind: registry
target: rust
depends: [native-aot-root-drivers, native-verified-artifact]
affects: [IH-AOT-AUTHORITY-1, IH-AOT-VERIFY-1]
---

# Operand transfers for the child delivery root drivers

Compile the fixed native fixture sources as strict Scripts with the ordinary
compiler before artifact preparation.
The five code atoms have the following lengths and SHA-256 digests.

| Driver | Bytes | SHA-256 |
| --- | ---: | --- |
| seed | 909 | `eccf38ae1a1f84bd83936ff66ff0d0a56ce0cc60f1f0642be40a4f0149ed2a88` |
| invoke | 643 | `84c24c477edf6e72e7f1d7d3ac39e09348c118d397186c7a8176bf277836eb44` |
| refusals | 835 | `ed298a2c5b446bccf0376445bc70f81431d705bc9f9d20a57002dabcc3a50c17` |
| authority | 812 | `3d740631e2fcd93a587b6fc4f1f81a2867815fa5a411d36c425ca33c82be08ee` |
| second | 218 | `eb7d4191e62786bd12d324aca13d857a95dd259a3a542e45aba7dc02319a8713` |

The existing object, call, reference, and literal transfers cover `second`
and the ordinary expressions in the other drivers.
Nested object literals use distinct temporary slots and a one-byte integer
flag operand on each `NEW_PROPERTY`.
The longest literal in `seed` starts at byte 384 and fits `STRING_1`.
Catch blocks in `seed`, `invoke`, `refusals`, and `authority` use
`NEW_LOCAL EXCEPTION LET_LOCAL_1 POP` and unwind the catch binding.

Profile 4 extends the operand rules for the remaining compiler forms as follows.

- Decode `CODE_2` as an unsigned little-endian body span.
  The same function, bounded child, function environment and capture sequence
  govern both code widths.
  `refusals` uses it at 59 and 96, and `authority` at 414.
- `CONST_CLOSURE_1` initializes a declared, uninitialized cell from the top
  ordinary value and leaves the value on the stack.
  Reads and writes to initialized cells retain runtime const semantics.
- `refusals` uses a strict Script prologue to expose closure cells to name
  resolution for syntactic direct eval.
  Its `UNDEFINED WITH` at 22–23 follows the reserved prefix of fresh closure
  declarations.
  In that form, require one `STORE_1` for each fresh cell in declaration
  order, then `POP` the environment marker.
  Function-environment captures keep their separate initialization rules.
- Direct `EVAL` at `refusals` offsets 464 and 665 consumes the separate
  integer literal count of one immediately before the opcode.
  Check the one argument, result and frame markers, callee, and ordinary
  receiver using the call stack shape.
  The runtime supplies the existing source admission behavior and evaluates
  non-String arguments through the ordinary eval operation.
- `authority` constructs four anonymous function objects at 560, 584, 609,
  and 634 to read their constructor properties.
  Each body is exactly `BEGIN_STRICT 0`, the matching generator or async
  start opcode when applicable, and `UNDEFINED POP END`.
  Check the matching function kind and complete body, and require a
  function environment with zero stores.
  Verify and record each body as a separate inline entry.
- The ordinary arrow at `authority` offset 417 ends at 546 with an implicit
  undefined completion on both successful paths through its handler.
  An inline `END_ARROW` can use the result initialized by the call frame.
  The Script's `RETURN` still requires an explicit result.
