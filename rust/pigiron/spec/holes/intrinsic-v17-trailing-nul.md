---
id: intrinsic-v17-trailing-nul
kind: hole
class: check-gap
status: resolved
applied: [intrinsic-manifest-v17]
found-by: adversary-checks
about: [INTRINSIC-V17-ID-1, INTRINSIC-V17-SHAPE-1]
evidence: [spec/holes/evidence/intrinsic-manifest-v17/adv-exact-nul.rs, spec/holes/evidence/intrinsic-manifest-v17/breadth-witnesses.txt, spec/holes/evidence/intrinsic-manifest-v17/breadth-classifications.txt, spec/holes/evidence/intrinsic-manifest-v17/semantic-outcomes-before-port.json, spec/holes/evidence/intrinsic-manifest-v17/semantic-mutants-breadth.json, spec/holes/evidence/intrinsic-manifest-v17/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v17/breadth-port.sha256, spec/holes/evidence/intrinsic-manifest-v17/breadth-port-graph-check.txt, spec/holes/evidence/intrinsic-manifest-v17/breadth-port-native-check.txt, spec/holes/evidence/intrinsic-manifest-v17/semantic-mutants-valid.json, spec/holes/evidence/intrinsic-manifest-v17/semantic-outcomes-after-port.json, spec/holes/evidence/intrinsic-manifest-v17/breadth-port-mutation.txt]
---

# Trailing null code units in v17 lookups

The six-test suite let `v17-own-string-nul-identity-length` survive.
That change resolves `length\0` as the own property `length` on
`AsyncIterator.prototype[@@asyncIterator]`.

The closed [v17 contract](../nodes/intrinsic-manifest-v17.md) requires exact UTF-8 identity
and exact UTF-16 string key lookup.
INTRINSIC-V17-ID-1 fixes the enumerated identities, and INTRINSIC-V17-SHAPE-1 fixes
their ordered own keys.
The vector explicitly includes trailing-NUL variants.
The [profile decision](../decisions/async-generator-profile.md) selects this eight-identity
extension with the inherited v16 graph.
The v17 node cites the [async iterator](../upstream/ecma262-async-generator-iterator.md),
[async generator objects](../upstream/ecma262-async-generator-objects.md), and
[async generator function](../upstream/ecma262-async-generator-function.md) sources for
the underlying intrinsic roles.

## Resolution

The byte-for-byte port is
[`check/adv-exact-nul.rs`](../../gen/intrinsic-manifest-v17/check/adv-exact-nul.rs).
Its test `adv-exact-nul::trailing_nul_is_part_of_each_identity_and_own_string_query`
appends U+0000 to each enumerated identity and to each own string key.
The isolated pinned Cargo run passed against the original and returned the designated
false verdict against the mutation.
The shared before-port outcome record preserves all 47 attempts, including the three
invalid mutations.
The pinned graph check and a separate frozen Rust 1.91.1 Cargo run each passed all eight
tests under the default featureless profile.
The pinned replay records the ported witness killing `v17-own-string-nul-identity-length`.
It killed all 44 valid semantic edits, with no survivors, invalid results, or timeouts.
