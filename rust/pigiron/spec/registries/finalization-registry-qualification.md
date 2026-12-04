---
id: finalization-registry-qualification
kind: registry
target: rust
depends: [finalization-registry, test262, weak-collections-qualification]
affects: [FINALIZE-SURFACE-1, FINALIZE-REGISTER-1, FINALIZE-UNREGISTER-1, FINALIZE-LIVE-1, FINALIZE-DISCOVERY-1, FINALIZE-DELIVER-1, FINALIZE-ORDER-1, FINALIZE-DURABLE-1, FINALIZE-BOUNDS-1]
---

# Native FinalizationRegistry qualification

## Pinned strict Test262 inventory

Apply the [Test262 contract](../nodes/test262.md) to the
[FinalizationRegistry release profile](../nodes/finalization-registry.md).
The pinned corpus has 49 files tagged `FinalizationRegistry`, each with a strict and
sloppy Script variant.
There are 47 in `test/built-ins/FinalizationRegistry/`, one in `Object/seal/`, and
one in `WeakRef/prototype/deref/`.
The current [release selector](../../conformance/profile.json) admits 44 strict
variants, bringing the profile 67 inventory to 38,207 selected variants.
The four WeakRef cases remain excluded under `gc-observation`, and the cross-realm
case is excluded under `test262-host-capability`.

| Strict originals | Count | Release treatment |
| --- | ---: | --- |
| Constructor and global | 14 | Qualify constructor metadata, identity, call and construction, NewTarget fallback, abrupt prototype lookup, and callback validation and storage. |
| Prototype | 4 | Qualify the prototype link, constructor link, descriptor and symbol tag. |
| `prototype/register/` | 16 | Qualify metadata, receiver branding, weak identity validation, arbitrary holdings, equality and valid registrations. |
| `prototype/unregister/` | 9 | Qualify metadata, receiver branding, token validation and object and fresh-symbol token removal. |
| `Object/seal/seal-finalizationregistry.js` | 1 | Qualify sealing a registry instance. |
| `FinalizationRegistry/proto-from-ctor-realm.js` | 1 | Retain the Test262 host-capability exclusion for `$262.createRealm()`. Qualify prototype fallback through the supported compartment path wherever reachable. |
| Originals also tagged `WeakRef` | 4 | Retain the WeakRef exclusion. These cover invalid callback and receiver vectors that instantiate WeakRef, and rejection of a registry by WeakRef deref. |

The four WeakRef-dependent paths relative to `test/built-ins/` are
`FinalizationRegistry/target-not-callable-throws.js`,
`FinalizationRegistry/prototype/register/this-does-not-have-internal-target-throws.js`,
`FinalizationRegistry/prototype/unregister/this-does-not-have-internal-cells-throws.js`
and `WeakRef/prototype/deref/this-does-not-have-internal-target-throws.js`.
Cover the relevant registration, constructor and brand checks with admissible values
in the native vectors.
`ShadowRealm/prototype/evaluate/globalthis-available-properties.js` also mentions
FinalizationRegistry and is already excluded under the later-proposal rule.

The 44 applicable originals depend on synchronous JavaScript surface behavior.
None of the 49 strict tagged cases calls the host garbage collector, awaits a cleanup
callback or exercises `cleanupSome`.
The pin's `host-gc-required` staging cases and nonstandard cleanup entry points
remain outside the deterministic release surface.
A host-GC callback test would require a separate review of its scheduling assumptions.
Keep eligibility and explicit consumer cleanup delivery covered by native tests.
Review any incompatible mutable-primordial assumptions by exact case, variant,
profile and source digest.
A blocked harness or an excluded case supplies zero passes.

## Native profile 67 baseline

Seven standalone Rust checks pass for the
[successor intrinsic metadata](../nodes/intrinsic-manifest-v34.md), including the four
new records, predecessor identities and fieldwise equality.
Guest dispatch, registration cells and cleanup delivery are still pending.
The generated metadata's graph lock awaits reviewed predecessor locks starting at v30.

The `finalization-registry-development` shard ran all 44 selected strict originals
using the release selector.
All 44 stopped in `sta.js` when it assigned `Test262Error.prototype.toString` through
the frozen inherited property.
The adapter reported a runtime TypeError in harness script 1 for every case.
No case body ran and no case passed.

| Input | Identity |
| --- | --- |
| Test262 revision | `380d42b73e4b386bdd4364655ca130b03c3ba735` |
| Corpus tree SHA-256 | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Release selector SHA-256 | `ff98c1dde4ee175e5c8138dbcd11a7e52ab9c2761e7126e08681847668441942` |
| Native adapter SHA-256 | `fcc69266fc12d6f90ad8ff69f1df8abf325fb7f81fcc6c1e4807df7d6c5341d3` |
| Original shard report SHA-256 | `07dc1feb0302d0a8bc04f2699c67b18b054ec52956ea4635627a51d98743a290` |

The run used the optimized native adapter on Darwin arm64 with Rust 1.91.1,
the default one million fuel credits per script, and a 30-second per-case wall limit.
Fetch the pinned corpus as described in the [native runner instructions](../../conformance/README.md).

```sh
corpus=/tmp/test262-380d42b73e4b386bdd4364655ca130b03c3ba735
cargo build --release -p pigiron --bin pigiron-test262 --features conformance-cli --locked
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" --script-profile 67 \
  --inventory --report /tmp/pigiron-fr67-release-inventory-current.json
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" --script-profile 67 \
  --engine target/release/pigiron-test262 --shard finalization-registry-development \
  --timeout 30000 --report /tmp/pigiron-fr67-release-current.json
```

The preceding release selector,
`cb9c8a6b2921050f9830025e913dae5e4f3adef14a0a4ba9e4c267ae78b58407`,
excluded all 49 strict tagged variants and selected 38,163 variants overall.
An isolated selector with hash
`b7d1ba91037f1cd1dcaad3b9bce1c262620d3c1cd7931c7fc6b763623a2d3f18`
first ran the 44 originals and produced identical executed case records.
The `weak-collections-development` profile 67 replays matched all 185 executed
records and replies across the preceding and current selectors in both harness modes.
The original harness recorded 185 harness errors.
The own-method diagnostic recorded 138 passes, 14 failures and 33 harness errors.

Separately, this native adapter request returned `status: "normal"` and
`harnessEvaluated: 0`, establishing the predecessor's guest-visible global surface.

```sh
node --input-type=module <<'JS' | target/release/pigiron-test262
const source = `"use strict";
if (typeof FinalizationRegistry !== "undefined" ||
    "FinalizationRegistry" in globalThis ||
    typeof WeakRef !== "undefined" || "WeakRef" in globalThis ||
    typeof WeakMap !== "function" || typeof WeakSet !== "function")
  throw new Error("unexpected weak globals");`;
console.log(JSON.stringify({ scriptProfile: 67, source, harness: [] }));
JS
```

## Release evidence

Keep the existing [WeakMap and WeakSet strict replay](weak-collections-qualification.md)
as a predecessor comparison.
Run the 44 applicable FinalizationRegistry originals on the implementation profile and
record every outcome, with distinct records for any modified-harness diagnostic.
The strict original outcomes above are a baseline and provide no qualification of the
release implementation.

Run the [native FinalizationRegistry vectors](../nodes/finalization-registry.md#vectors)
through the normal native delivery and persistent-store paths.
Use explicit cleanup inputs to check eligibility, selected-owner order, callback limits,
unregister during cleanup, callback throws, and ordering relative to promise jobs.
Check that discovery alone invokes no callback and leaves the input frontier unchanged.
Repeat the same committed inputs across reopen, interrupted maintenance and publication
retry, and compare eligibility, callback effects, fuel and outputs.
Check interaction with live and dead WeakMap ephemerons and WeakSet membership against
the exact pre-delivery state, including earlier staged deliveries in the same group.
