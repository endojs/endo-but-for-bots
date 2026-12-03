---
id: intrinsic-v17-bare-constructor-identities
kind: hole
class: check-gap
status: resolved
applied: [intrinsic-manifest-v17]
found-by: adversary-checks
about: [INTRINSIC-V17-ID-1]
evidence: [spec/holes/evidence/intrinsic-manifest-v17/adv-absent-constructor-identities.rs, spec/holes/evidence/intrinsic-manifest-v17/breadth-witnesses.txt, spec/holes/evidence/intrinsic-manifest-v17/breadth-classifications.txt, spec/holes/evidence/intrinsic-manifest-v17/semantic-outcomes-before-port.json, spec/holes/evidence/intrinsic-manifest-v17/semantic-mutants-breadth.json, spec/holes/evidence/intrinsic-manifest-v17/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v17/breadth-port.sha256, spec/holes/evidence/intrinsic-manifest-v17/breadth-port-graph-check.txt, spec/holes/evidence/intrinsic-manifest-v17/breadth-port-native-check.txt, spec/holes/evidence/intrinsic-manifest-v17/semantic-mutants-valid.json, spec/holes/evidence/intrinsic-manifest-v17/semantic-outcomes-after-port.json, spec/holes/evidence/intrinsic-manifest-v17/breadth-port-mutation.txt]
---

# Bare constructor identity queries in v17

The six-test suite let `v17-bare-iterator-identity` survive.
That change makes the bare identity query `AsyncIterator` resolve to
`AsyncIterator.prototype`.

INTRINSIC-V17-ID-1 and the exact UTF-8 lookup rule in the closed
[v17 contract](../nodes/intrinsic-manifest-v17.md) admit the eight listed canonical
names and the retained v16 names.
The table and adjacent prose specify the prototype names, the absence of
independent AsyncIterator and AsyncGenerator constructors, and the canonical
name `InertAsyncGeneratorFunction` for the dynamic constructor.
The [profile decision](../decisions/async-generator-profile.md) selects this extension.
The v17 node cites the [async iterator](../upstream/ecma262-async-generator-iterator.md),
[async generator objects](../upstream/ecma262-async-generator-objects.md), and
[async generator function](../upstream/ecma262-async-generator-function.md) sources for
the underlying intrinsic roles.

## Resolution

The byte-for-byte port is
[`check/adv-absent-constructor-identities.rs`](../../gen/intrinsic-manifest-v17/check/adv-absent-constructor-identities.rs).
Its test `adv-absent-constructor-identities::async_iteration_has_no_bare_constructor_identity`
checks `AsyncIterator`, `AsyncGenerator` and `AsyncGeneratorFunction`.
The isolated pinned Cargo run passed against the original and returned the designated
false verdict against the mutation.
The shared before-port outcome record preserves all 47 attempts, including the three
invalid mutations.
The pinned graph check and a separate frozen Rust 1.91.1 Cargo run each passed all eight
tests under the default featureless profile.
The pinned replay records the ported witness killing `v17-bare-iterator-identity`.
It killed all 44 valid semantic edits, with no survivors, invalid results, or timeouts.
