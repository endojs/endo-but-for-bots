---
id: string-char-code-at
kind: behaviour
target: rust
world: closed
prefix: STRCCA
depends: [string-slice-code-units, intrinsic-manifest-v20, fuel-balance]
sources: [upstream:ecma262-string-char-code-at, upstream:ecma262-string-slice-integer, upstream:ecma262-string-coercion, upstream:ecma262-string-tostring, upstream:ecma262-string-require-object-coercible, upstream:ecma262-string-getmethod]
---

# Native String.prototype.charCodeAt

## Contract

The strict Script method reads one UTF-16 code unit and returns a primitive Number.
It is a generic, synchronous native callable in the locked String prototype graph.
Use the [native development tuple](../registries/script-string-char-code-at.md).

## Requirements

- **STRCCA-CALL-1** Read the actual receiver and reject nullish values with TypeError.
  Then perform abstract ToString exactly once on that receiver, with string-hint
  ToPrimitive for objects. After capturing its UTF-16 units, apply ToIntegerOrInfinity
  to argument zero, using undefined on omission. The number hint applies to objects.
  Convert the position even on an empty String. Later arguments take the ordinary
  call evaluation and handoff path and undergo no conversion by this method.
  Reuse STRCU-COERCE-1 for coercion, including GetMethod, fallback method ordering,
  exact guest throws and Symbol errors. A primitive BigInt receiver uses the
  inherited decimal String coercion. A BigInt position, including a hook result,
  throws through abstract ToNumber.
- **STRCCA-INDEX-1** Use the entire admitted binary64 domain. ToIntegerOrInfinity
  maps NaN and either zero to zero, retains both infinities and truncates finite
  fractions toward zero. Return the VM Number NaN if the result is negative,
  infinite or at least the captured UTF-16 length. Compare before narrowing.
  Otherwise return the exact nonnegative binary64 Number for the unsigned unit
  at that zero-based index, including positive zero for NUL. Preserve lone
  surrogates and distinguish the two units of a valid pair. There is no relative
  indexing, modulo reduction or code-point decoding.
- **STRCCA-REENTER-1** Use ordinary lookup, call, reentry and turn paths for
  coercion as in STRCU-REENTER-1. Keep the position rooted during receiver
  coercion and retain the captured String across position conversion.
  Look up position hooks only when that conversion is reached. Keep separate
  invocation-local state during reentry. Abrupt completion ends the operation
  at the failed step, propagating the exact guest throw where applicable.
  Retain the inherited call depth, resource stop and turn finalization rules.
  The intrinsic has no native side effects, continuation records or new roots.
  Hooks may have guest effects under the inherited turn and rollback rules.
- **STRCCA-FUEL-1** Charge inherited native entry (1) after reference validation.
  After the nullish check, charge 1 for receiver conversion and reuse the exact
  metered string-hint and String helper work of STRCU-FUEL-1, including the width
  check and ceil(input units / 64) before copying a primitive String.
  Preserve the inherited 65,536-unit and argument ceilings. An oversized
  converted receiver stops before position conversion. For BigInt receivers use
  the inherited decimal helper, including its width checks and import, chunk and
  output materialization tariffs. Do not add a String-copy debit to its owned
  decimal result. Then pay the inherited
  metered Number debit (1) before ToNumber, including for an omitted position,
  and use all existing Number conversion charges. This debit covers constant
  truncation, bounds comparison, one unit read and construction of a scalar
  Number. There is no result copy debit. Ordinary caller, handoff, property,
  hook and result handling costs still apply. For a pre-existing primitive
  String and primitive Number position this leaf costs 3 + ceil(input units / 64).
  A failed debit leaves that debit's balance unchanged, preserves earlier
  debits and prevents subsequent conversion, reads and return. Propagate Fuel
  under inherited rollback and replay rules.
- **STRCCA-ABI-1** Resolve the method through ordinary property access and share
  its canonical locked identity across compartments of an isolate using the
  selected manifest. Use the existing native callable and reference codec paths
  for extraction, call, apply, bind, Reflect.apply, dormant state and property
  values. Construction follows the absent-construct path. Reopen and transfer
  references only with the authenticated originating tuple as specified in the
  registry. Earlier manifest decoders reject the exact new native name.
- **STRCCA-QUAL-1** Independently qualify the directed vectors, native manifest,
  restart and deterministic fuel behavior. Apply the original corpus checks in
  the [Test262 registry](../registries/string-char-code-at-test262.md).
  Attribute prerequisites to their actual feature and phase. A reached applicable
  body that fails because of this method blocks qualification.

## Vectors

| Check | Native witness and expected outcome |
| --- | --- |
| Call and order | Borrow through each standard call route. Use null and undefined receivers with a throwing position getter; it must stay uncalled. A boxed String can override an own conversion method. Record receiver and exact string/number hints. A position hook still runs for empty input, and later actual arguments' hooks stay uncalled. |
| Abrupt and nested | A receiver hook changes the position lookup. The position hook reenters charCodeAt with a different String, then mutates the outer receiver; outer read uses the captured units. Test exact thrown object identity, ordinary fallback, noncallable exotic methods, object results, Symbol and BigInt positions, and BigInt receiver text. |
| UTF-16 and Number | Read units of [0000 D83D DE00 D800 0041 DC00 FFFF] individually. Probe omission, undefined, NaN, -0, -0.99, -1, -1.99, 1.99, length, huge finite magnitudes and both infinities. Verify NaN with the guest predicate and exact successful Number bits. Cross-check both binary64 signs, all exponent fields and boundary significands against exact rational truncation and bounds. |
| Exact fuel | Independently bracket native entry, receiver conversion, String-copy and Number debit at one less and exact required balance. Include primitive widths 0, 1, 64, 65, 65,536 and recording/throwing hooks. Check absent later effects after Fuel and deterministic successful replay after the failed delivery. |
| Saved callable | Persist an ordinary property and dormant bound function containing the reference, then invoke after fresh-process SQLite reopen and typed transfer. Compare against the canonical property in two compartments. Check exact transferred payloads, figures and final guest state against uninterrupted execution. Substitute the new name into a predecessor reference and require rejection before use or publication. |

## Decisions

[Native successor and fuel schedule](../decisions/string-char-code-at-admission.md).

## Open questions

Implementation and independent native qualification are pending.
