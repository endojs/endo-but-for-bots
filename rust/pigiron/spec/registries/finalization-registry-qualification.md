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
Cover logical GC clearing and eligibility and separate consumer cleanup delivery in native tests.
Review any incompatible mutable-primordial assumptions by exact case, variant,
profile and source digest.
A blocked harness or an excluded case supplies zero passes.

## Native profile 67 baseline

Seven standalone Rust checks pass for the
[successor intrinsic metadata](../nodes/intrinsic-manifest-v34.md), including the four
new records, predecessor identities and fieldwise equality.
Profile 67 predates guest registration cells.
Profile 68 implements synchronous construction, registration and unregistration.
Consumer-scheduled cleanup remains open.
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

## Native profile 68 development shard

The explicit native profile 68 adapter ran all 44 selected strict originals from Test262
revision `380d42b73e4b386bdd4364655ca130b03c3ba735`.
The [case ledger](finalization-native68-cases.tsv) records the source digest and both reported
outcomes for each variant.

| Run | Cases | Passes | Harness errors | Body failures |
| --- | ---: | ---: | ---: | ---: |
| Official, unchanged harness | 44 | 0 | 44 | 0 |
| Own-method diagnostic | 44 | 31 | 12 | 1 |

The official run stopped in the original `sta.js` in every case, with the same
`TypeError` at harness script 1 as the profile 67 baseline.
The original case bodies were never reached.
The separate diagnostic changes only the inherited `toString` assignment in `sta.js`
to an own-property definition.
Its 12 harness errors reached the prescribed `propertyHelper.js`, which throws
`ReferenceError` at its first lookup of the omitted global `Function`.
The diagnostic's one body failure is `FinalizationRegistry/proto.js`, which also
references the omitted global `Function` when comparing against `Function.prototype`.
The native Script test verifies the prototype identity against the shared intrinsic
obtained via `Object.getPrototypeOf(Object)`.

| Input or output | SHA-256 |
| --- | --- |
| Pinned corpus tree | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Runner and selector | `63ef113242f9c8e198c013fc2e7528fded46ff58f5d166ff7ba9d9a9fd6fbac5` |
| Optimized native adapter | `58033986e087c2e4c851b6c26c0e4e2106dc34a8ecf229300534049fed5598ab` |
| Official profile 68 report | `7eab9eb89f524d9e1feeb613228720cc4760868feb57a69b68245012c01dda27` |
| Own-method diagnostic report | `0d5ccf23cb6074cac96ce8c4a5541dcba8e97adfe136d19fa03c36461b7c43b0` |

The runs used Darwin arm64, Rust 1.91.1, Node.js 22.23.4, the default one million fuel
credits per script, and a 30-second per-case wall limit.
Obtain the pinned corpus using the [native runner instructions](../../conformance/README.md).
Both commands exit with status 1 and write their reports with the observed errors.

```sh
corpus=/tmp/test262-380d42b73e4b386bdd4364655ca130b03c3ba735
cargo build --release --locked -p pigiron --bin pigiron-test262 --features conformance-cli
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" --script-profile 68 \
  --engine target/release/pigiron-test262 --shard finalization-registry-development \
  --timeout 30000 --report /tmp/pigiron-fr68-official.json
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" --script-profile 68 \
  --engine target/release/pigiron-test262 --shard finalization-registry-development \
  --timeout 30000 --diagnose-own-method --report /tmp/pigiron-fr68-diagnostic.json
```

## Native profile 69 development shard

The opt-in native adapter ran the same 44 strict originals on profile 69.
All 44 stopped at the original harness assignment in `sta.js`.
The own-method diagnostic passed 31, stopped in `propertyHelper.js` for 12 and
reached one body failure in `FinalizationRegistry/proto.js`.
The diagnostic still lacks the global `Function` binding used in those 13 cases.
The complete case records, including replies, matched the profile 68 records in each run.
The [profile 68 ledger](finalization-native68-cases.tsv) therefore also gives the
per-case outcomes and first blockers on profile 69.
Neither run changes the lockdown policy or establishes release conformance.

Reproduce with the [profile 69 adapter commands](../../conformance/README.md).
For the second run add `--diagnose-own-method` and give the report a different path.
These runs used the pinned corpus above, Darwin arm64, Rust 1.91.1, Node.js 22.23.4,
the Cargo dev profile with debug information and incremental compilation disabled,
one million credits per script and a 30-second per-case wall limit.

| Input or output | SHA-256 |
| --- | --- |
| Runner and selector | `842cb6af1b69484f61dbaa61f50914e195cbb1d3d1457c02a551937274e6ffec` |
| Native profile 69 adapter | `78421c2386a839ce8f356227b447d0a58e09f6dba6c327879a5a8b78e78203d8` |
| Official profile 69 report | `589e94137e7f3fb870380f4a5ac8b0f52d54af042970c27efbad2bca0a476387` |
| Own-method diagnostic report | `4b0b3f6c1fb7701f411bb79781c5a042626f986d15617a044d7fc02451e07fcb` |

The [public native tests](../../tests/native_finalization.rs) separately exercise the
consumer's collection and cleanup inputs on memory and SQLite.
The [process-loss tests](../../src/vm/finalizer_job/tests/successor/process.rs) check
unpublished replay and recovery of an acknowledged or unacknowledged commit.
Test262 guest scripts cannot initiate those host operations.

## Release evidence

Keep the existing [WeakMap and WeakSet strict replay](weak-collections-qualification.md)
as a predecessor comparison.
Run the 44 applicable FinalizationRegistry originals on the implementation profile and
record every outcome, with distinct records for any modified-harness diagnostic.
The strict original outcomes above are a baseline and provide no qualification of the
release implementation.

Run the [native FinalizationRegistry vectors](../nodes/finalization-registry.md#vectors)
through the normal native delivery and persistent-store paths.
Use the empty logical GC input to check clearing and eligibility, including interactions with
live and dead WeakMap ephemerons and WeakSet membership against the exact pre-delivery state.
Include earlier staged deliveries in the same group.
Check that successful logical GC consumes one frontier position, stages clearing and eligibility
atomically, and dispatches no guest code.
Separate a successful GC from cleanup with sealing and with publication, including reopen before
cleanup, and exercise cleanup against the current eligible index without fresh discovery.
Use explicit cleanup inputs to check dispatch order, callback limits, unregister during cleanup,
callback throws, and ordering relative to promise jobs.
Repeat the same ordered inputs across reopen, interrupted physical maintenance and publication
retry, and compare clearing, eligibility, callback effects, fuel, frontier and outputs.
