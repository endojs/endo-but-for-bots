# Native manifest witness verdicts

The first native port was byte-for-byte identical to the three archived witness files.
All 10 checks passed on the original implementation.
[The exact-port audit](exact-port.json) ran all 55 mutants: 46 were killed, eight
survived with their original equivalent rulings, and VM04 was invalid.
VM04 removes `Promise.any` from enumeration.
The Rust mutation target marks the run invalid when any check reports an error
other than the expected assertion verdict, even when another check returns an
assertion failure.

The ported witnesses now report an assertion failure when a prescribed result is
missing:

- `adv-exact-identity-names.rs` covers each canonical identity queried in the
  name probe under INTRINSIC-V14-ID-1.
- `adv-exact-own-keys.rs` covers the `Promise` and `Promise.any` identities and
  the prototype edge from `Promise.any` under INTRINSIC-V14-SHAPE-1.
- `adv-registry-admission.rs` covers the registered `species` symbol under
  INTRINSIC-V14-SHAPE-1.

The revised witnesses use the same inputs, predicates and passing conditions.
Only the failure verdict for each missing public result changed.

The revised graph check passed all 10 tests.
[The final native audit](../../../gen/intrinsic-manifest-v14/mutation.json) ran
all 55 mutants and killed 47, including VM04 and all 12 original gap mutants.
Eight survived with their original equivalent rulings.
There were no invalid mutants or timeouts.
