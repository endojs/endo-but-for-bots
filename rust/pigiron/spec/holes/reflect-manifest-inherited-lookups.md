---
id: reflect-manifest-inherited-lookups
kind: hole
about: [INTRINSIC-V16-ID-1, INTRINSIC-V16-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v16]
evidence: [spec/holes/evidence/intrinsic-manifest-v16/predecessor-values.json, spec/holes/evidence/intrinsic-manifest-v16/predecessor-values.rs, spec/holes/evidence/intrinsic-manifest-v16/before-port.json, spec/holes/evidence/intrinsic-manifest-v16/exact-port.json, spec/holes/evidence/intrinsic-manifest-v16/second-round.json, spec/holes/evidence/intrinsic-manifest-v16/second-exact-port.json, spec/holes/evidence/intrinsic-manifest-v16/third-round.json, spec/holes/evidence/intrinsic-manifest-v16/third-exact-port.json, spec/holes/evidence/intrinsic-manifest-v16/after-third-port.json, spec/holes/evidence/intrinsic-manifest-v16/fourth-exact-port.json, spec/holes/evidence/intrinsic-manifest-v16/static-f09.json, spec/holes/evidence/intrinsic-manifest-v16/isolated-cargo.json, gen/intrinsic-manifest-v16/mutation.json]
---

# Reflect manifest inherited lookups

The [v16 contract](../nodes/intrinsic-manifest-v16.md) lifts v15 identities and
preserves its lookup behavior alongside the two new Reflect functions.
The [Reflect call profile](../decisions/reflect-call-profile.md) selects the
revision using the pinned [Reflect object](../upstream/ecma262-reflect-object.md),
[`Reflect.apply`](../upstream/ecma262-reflect-apply.md), and
[`Reflect.construct`](../upstream/ecma262-reflect-construct.md) source records.
The [v15 Rust contract](../nodes/intrinsic-manifest-v15.md#rust-contract) inherits
the [`Id` traits specified in v9](../nodes/intrinsic-manifest-v9.md#rust-contract).

## Resolution

| Round | Faults exposed | Independent witness ported |
| --- | --- | --- |
| First | `S12`, `S45`, `S53`: padded native IDs, abbreviated inherited own keys, and trailing-space protected names | `adv-inherited-lookups.rs` |
| Second | `S54`–`S56`: case-folded symbol names, truncated UTF-16 protected names, and prototype-chain lookup for own symbols | `adv-inherited-symbol-identity.rs` |
| Third | `F01`–`F03`: prototype-chain lookup for own strings, BOM-stripped native IDs, and masked UTF-16 own keys | `adv-query-boundaries.rs` |
| Fourth | `F04`–`F08`: fullwidth normalization in four query families and Kelvin sign substitution in native IDs | `adv-unicode-spellings.rs` |
| Fourth, static | `F09`: dropped `Hash` from the public revision-local `Id` | `adv-rust-id-hash.rs` |

The [original run](evidence/intrinsic-manifest-v16/before-port.json) recorded 45
runtime kills, five survivors and three invalid alternatives.
[Revised S08, S09 and S21](evidence/intrinsic-manifest-v16/revised-three.json)
all compiled and failed runtime checks.
The [second replay](evidence/intrinsic-manifest-v16/after-second-port.json)
killed 54 of 56 cases, and the
[third replay](evidence/intrinsic-manifest-v16/after-third-port.json) killed 57 of 59.
The [fourth independent replay](evidence/intrinsic-manifest-v16/fourth-exact-port.json)
confirmed five runtime assertion failures on `F04`–`F08`.
The [combined native replay](../../gen/intrinsic-manifest-v16/mutation.json) killed 62 of
64 cases with two equivalent survivors.

`S15` and `S17` are equivalent over the frozen v15 registry.
Every reachable inherited static string is already trim-stable, and every inherited
own descriptor already has `enumerable: false`.
The [static F09 check](evidence/intrinsic-manifest-v16/static-f09.json) passed against
the original crate and failed at Rust type checking against the mutant because
`Id: Hash` is required to collect and query the identities in a `HashSet`.
The [mutation tool marked F09 invalid](evidence/intrinsic-manifest-v16/f09-independent-mutation.json)
after compilation failed.
F09 is excluded from the runtime denominator.

The [predecessor census](evidence/intrinsic-manifest-v16/predecessor-values.json) records
all inherited own descriptors and static String values observed by a native executable
linked only to the locked v15 dependency. It also records the normative interface chain
and compares the mounted predecessor lock bytes with their Git blob.
