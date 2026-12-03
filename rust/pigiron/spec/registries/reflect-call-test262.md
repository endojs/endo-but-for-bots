---
id: reflect-call-test262
kind: registry
target: rust
depends: [reflect-call, script-reflect-call, intrinsic-manifest-v16, derived-classes-test262, test262, sqlite]
affects: [REFLECTCALL-QUAL-1, REFLECTCALL-APPLY-1, REFLECTCALL-CONSTRUCT-1, REFLECTCALL-LIST-1, REFLECTCALL-METER-1, REFLECTCALL-COMPAT-1, INTRINSIC-V16-SHAPE-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Native qualification for public Reflect call and construction

## Pinned inventory

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus
tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The [development inventory](reflect-call-test262-cases.tsv) has 20 strict IDs
and SHA-256 `591053a4439cf07c59f6a2967569c96ae67ee95133967321f4a8f5b771e9b9a5`.
Its first column after the header, each ID followed by a line feed, has SHA-256
`cfb583c58ebfec79a3889fc1365e40dac9b56f80d740604545c17abfaf374e56`.

From the engine-free selector inventory take every strict row under
`test/built-ins/Reflect/apply/` and `test/built-ins/Reflect/construct/`, including
the review row, and the exact companion
`test/language/statements/class/subclass/default-constructor-spread-override.js#strict`.
Keep selector outcome, reason, phase, error type and ordered includes.
Use `evaluate` for ordinary evaluation and `-` for an absent field.
Sort by case ID.
The 19 selected rows use ordinary evaluation. The one review row keeps its review status.
These inputs do not record results.

Qualify with the native adapter, unchanged official sources and harness, and identical
runner, corpus and policy bytes for v34 and v35. Preserve actual outcomes and distinguish
harness failures, admitted guest evaluation and unexecuted reviews.
Run an exact-ID baseline comparison outside the focused shard using the full inventory
and account for changes, including cases whose harness uses `isConstructor.js`.
Preserve the 134 other strict Reflect rows in the full report, including inherited
`Reflect.ownKeys` behavior. Broader Reflect methods, Proxy, Date, global Function and
runtime compilation retain their inherited dispositions.
Do not disable assertions, inject those capabilities, relabel results or modify broad
selection to manufacture a pass.

| Cases or circumstance | Independent disposition and qualification check |
| --- | --- |
| `apply/apply.js`, `apply/length.js`, `apply/name.js`, `construct/construct.js`, `construct/length.js`, `construct/name.js` | ES2025 tests configurable metadata or writable namespace edges. Preserve the actual official results and prove the locked tuple and exact values independently. |
| `apply/arguments-list-is-not-array-like-but-still-valid.js` | Runtime-compilation review includes `new Function()`. Keep the review and use an admitted ordinary function object as a direct array-like witness. |
| `construct/not-a-constructor.js` | The official test uses global Function as an argument to a rejected `new` expression. Argument resolution can fail before the construct role check. Check the same role with an admitted ordinary function argument independently. |
| `construct/newtarget-is-not-constructor-throws.js`, `construct/target-is-not-constructor-throws.js` | The official tests eventually evaluate absent `Date.now`. Use an admitted nonconstructible callable to prove the corresponding checks independently. |
| Default derived constructor companion | The test can fail when replacing the protected Array iterator. Preserve the official result and use an independent iterator-getter witness for list acquisition and default constructor forwarding. |
| A fixture or harness exits ahead of the claimed behavior | Record the actual phase, error kind and cause. Supply a separate direct Script witness for the behavior missing from that execution. |

## Direct native oracles

Run each line as separate strict Script. Compare exact Values, guest throw identity and
typed engine failures separately.

| Witness | Observation |
| --- | --- |
| `const a = {x: 7}; const f = function(v) { return [this === a, v]; }; const m = Reflect.apply; m(f, a, {0: 8, length: 1});` | `[true, 8]` |
| `let s = ''; const a = {get length() { s += 'l'; return {valueOf() { s += 'v'; return 2.9; }}; }, get 0() { s += '0'; this[1] = 9; return 8; }, get [Symbol.iterator]() { throw 1; }}; const r = Reflect.apply((a, b) => { s += 'c'; return a + b; }, null, a); [s, r];` | `['lv0c', 17]` |
| `const a = Object.create({get 0() {return this.x;}}); a.x = 9; a.length = 2; Reflect.apply((a, b) => [a, b], null, a);` | `[9, undefined]` |
| `let n = 0; const a = {get length() { n++; return 0; }}; try { Reflect.apply(42, null, a); } catch (e) {} try { Reflect.apply(class {}, null, a); } catch (e) {} n;` | `1` |
| `let n = 0; const a = {get length() { n++; return 0; }}; function T() {} try { Reflect.construct(T, a, undefined); } catch (e) {} try { Reflect.construct(() => {}, a); } catch (e) {} Reflect.construct(T, a); n;` | `1` |
| `const thrown = {}; let n = 0; const a = {length: 2, get 0() { throw thrown; }, get 1() { n++; }}; try { Reflect.apply(() => n++, null, a); } catch (e) { [e === thrown, n]; }` | `[true, 0]` |
| `function F(x, y) { this.v = [x, y, new.target]; } const B = F.bind(null, 2); function T() {} const proto = {}; const a = {length: 1, get 0() { T.prototype = proto; return 5; }}; const b = Reflect.construct(B, a, T); [b.v[0], b.v[1], b.v[2] === T, Object.getPrototypeOf(b) === proto, Reflect.construct(B, {length: 0}).v[2] === F];` | `[2, 5, true, true, true]` |
| `function F() { this.target = new.target; } function G() {} const B = G.bind(null); const b = Reflect.construct(F, [], B); [b.target === B, Object.getPrototypeOf(b) === Object.prototype];` | `[true, true]` |
| `class A { constructor(x) { this.x = x; this.t = new.target; } } class B extends A {} class C {} const b = Reflect.construct(B, {0: 5, length: 1, get [Symbol.iterator]() { throw 1; }}, C); [b.x, b.t === C, b instanceof C];` | `[5, true, true]` |
| `function T() {} const x = {}; const o = Reflect.construct(Object, [x], T); const a = Reflect.construct(Array, [3], T); [o === x, o instanceof T, Array.isArray(a), a.length, a instanceof T];` | `[false, true, true, 3, true]` |
| `const f = function(a) { return a; }; f[0] = 6; Reflect.apply(a => a, null, f);` | `6` |
| `const f = function() { return this; }; [Reflect.apply(f, null, []) === null, Reflect.apply(f, 3, []) === 3];` | `[true, true]` |

Also require the following paired and boundary controls.

- Probe primitive inputs, boxed strings, typed-array views, empty, missing, fractional,
  negative and Symbol lengths, a length getter mutating its own descriptor, a coercion
  callback throwing a sentinel, and a getter mutating a later inherited index.
  Run both methods and prove the target is called only after the final normal Get.
- Compare the native constructor families with their existing derived-class witnesses.
  Include distinct guest and native new targets, prototype getter failure and
  constructor-specific coercion ordering, object returns, brand-dependent operations,
  and fallback with a nonobject prototype. Repeat with a constructor from another
  compartment, including independently bound new targets and a body using its home global.
- In one isolate use distinct authorized compartments for the Reflect caller and
  strict target. Observe the callee's defining global and exact caller-supplied object
  receiver in the same call. Borrow a list getter defined in the target compartment
  and verify that it runs there with the original list object as its receiver.
- Verify both method roles and exact descriptors by direct Script and independent
  manifest inspection. Verify class constructors pass the callable precheck and later
  throw. Prove absent global Function and ordinary inert function behavior stay inherited.
- Verify exact count and byte caps, both neighboring values and the shared caps under
  reentry. Include reentry from a length getter, indexed getter and target call, and
  recursion through the Reflect identities. Distinguish length failure before any
  indexed Get from byte failure after the corresponding getter and before retention.
  Use one-below/exact fuel controls for observed checks, reads and retention.
- Compare data and accessor results containing the same 0-, 1-, 64- and 65-unit
  primitive strings, including a boxed String index, repeated references and a string
  receiver ignored by a bound target. Verify one-short and exact handoff budgets.
  An ordinary helper reached from an empty-list Reflect call must pay its normal
  argument cost when it receives a string created inside the target.
- Verify a failed delivery with staged effects rolls back and a retry starts with
  clear scratch counters. Exercise caught guest throws followed by a successful call.
  Save extracted and bound handles, then exercise reopen and transfer with native
  storage, including an ordinary async target retaining arguments across a yield.
  Require deterministic results and authenticated rolled-back or committed records.
- Produce and freeze v34 artifact and checkpoint bytes in an independent build
  containing only the qualified predecessor. Record the build revision, artifact
  and checkpoint digests, and the expected work and results for bare and retained
  consumer delivery. Reopen and replay those exact bytes through the new reader in
  their own tuples and compare values, names, work and records.
  Include a saved `Reflect.ownKeys` handle and verify that old Reflect omits both
  new keys. Do not regenerate artifacts or reseed the store before replay.
  Reject cross-tuple artifact, checkpoint, manifest and injected new native names.
  Check v35 bare and retained-consumer tuples exactly. The consumer invocation
  rules and codec are inherited.

## Native replay

Use the pinned corpus and release adapters from independent source snapshots.
The 229 frozen compiler, runtime and runner inputs match Git revision
`af450f7bece3550de08727a59e08a6bc9714dc53` byte for byte.
The predecessor revision and adapter provenance are in the
[derived-classes registry](derived-classes-test262.md#archived-artifacts).
Run both adapters with the profile 35 runner and its policy file.
Build the adapters with `cargo build --release -p pigiron --bin pigiron-test262
--features conformance-cli --locked`.
Use absolute paths for the corpus, runner, adapters and output directory.

```sh
mkdir -p "$out"
report() {
  label=$1 engine=$2 profile=$3
  shift 3
  report_status=0
  node "$runner" --target native --corpus "$corpus" --engine "$engine" \
    --script-profile "$profile" --report "$out/$label.json" "$@" || report_status=$?
  test "$report_status" -eq 1 && test -s "$out/$label.json"
}
for profile in 34 35; do
  engine=$new
  if [ "$profile" = 34 ]; then engine=$old; fi
  report "full-$profile" "$engine" "$profile" || exit 1
  report "shard-$profile" "$engine" "$profile" --shard reflect-call-development || exit 1
  report "diagnostic-$profile" "$engine" "$profile" --shard reflect-call-development \
    --diagnose-own-method || exit 1
done
report retained-34 "$new" 34 || exit 1
```

For the official comparison, join the `cases` arrays on path and variant.
Compare each reply, detail and inherited selection field, including rows without a reply.
Compare the historical full profile 34 array with both the predecessor replay and the
modern adapter's explicit profile 34 array.
Compare the focused official outcomes to the matching rows in the respective full arrays.
Read each separate diagnostic report from `diagnosticCases`.

## Independent capability controls

The frozen adapter evaluated strict Script controls for the harness blockers and
the targeted cases that stop before the behavior under test.
The adapter ran both official harness controls using the pinned bytes.

| Control | Native result |
| --- | --- |
| `assert.js` followed by `sta.js` and a sentinel guest body | Both profiles report a harness script 1 runtime TypeError before the guest body. An independent strict assignment to a guest function prototype's inherited `toString` produces the same error type. |
| `propertyHelper.js` | Both profiles report a harness script 0 runtime ReferenceError. Its top-level initialization reads the absent global Function. |
| Absent Date, Function and Proxy | Both profiles observe `typeof` equal to `'undefined'` for each global. Evaluating `Date.now` throws a runtime ReferenceError in each profile. |
| Method and argument roles | Both native methods reject construction. An arrow used as either target or new target causes TypeError before the argument list's length getter. `new Reflect.construct(Function, [], Function)` throws a ReferenceError during argument resolution. Replacing Function with an ordinary function reaches the TypeError. |
| Reflect namespace and method descriptors | The two distinct callable identities and each method's own name and length descriptors have the locked flags `false, false, false` in writable, enumerable and configurable order. The names are `apply` and `construct` and the lengths are 3 and 2. The namespace and both methods are frozen. Profile 34's native `Reflect.ownKeys` still lists its own key and omits the two new keys. |
| Array iterator protection and default forwarding | Replacing `Array.prototype[Symbol.iterator]` throws a runtime TypeError in both profiles. In profile 35 a throwing iterator getter on the list stays untouched and the derived default forwards the indexed value and explicit new target to its base constructor. |
| Unexecuted review's array-like control | An admitted ordinary function with an indexed property and its own arity serves as the list. The target receives that indexed value. |

## Focused native results

| Profile | Official shard | Own-method diagnostic |
| --- | --- | --- |
| 34 | 19 harness errors | 1 passed, 12 failed, 6 harness errors |
| 35 | 19 harness errors | 9 passed, 4 failed, 6 harness errors |

Each official run loads the pinned `assert.js` and `sta.js`.
All 19 official replies report a runtime TypeError in harness script 1, before
successful evaluation of `sta.js`.
That script attempts a strict assignment to an inherited locked `toString`.
The array-like case that uses runtime compilation remains a separate unexecuted
`runtime-compilation-applicability-review` row.

The diagnostic runner changes the installation of `Test262Error.prototype.toString`
to an own property definition and preserves the assertions.
Its result array is separate from the official release accounting.
For profile 35, the diagnostic results by strict case are as follows.

| Diagnostic outcome | Cases |
| --- | --- |
| Passed | `apply/arguments-list-is-not-array-like.js`, `apply/call-target.js`, `apply/not-a-constructor.js`, `apply/return-target-call-result.js`, `apply/target-is-not-callable-throws.js`, `construct/arguments-list-is-not-array-like.js`, `construct/return-with-newtarget-argument.js`, `construct/return-without-newtarget-argument.js`, `construct/use-arguments-list.js` |
| Harness script 2 runtime ReferenceError | The six `apply` and `construct` namespace, length and name cases include `propertyHelper.js`, whose top-level code reads Function. |
| Guest runtime throw with unnamed exception type | `construct/newtarget-is-not-constructor-throws.js` and `construct/target-is-not-constructor-throws.js` reach an assertion whose callback reads absent Date. `construct/not-a-constructor.js` reaches an assertion whose callback reads absent Function before the role check. |
| Guest runtime TypeError | The default derived constructor companion attempts to replace the locked Array iterator. |

## Full native comparison

The full reports each contain 103,719 exact path and variant IDs.
Both profiles account for 984 passes, 23,984 harness errors and 13,195
unimplemented outcomes among 38,163 attempted cases.
The same inventory also records 64,942 exclusions and 614 unclassified cases.
There are zero case-row differences between the official profiles, including
all 1,288 rows that list `isConstructor.js`.
All 134 other strict Reflect rows retain their harness error dispositions,
including the 13 strict `Reflect.ownKeys` rows.
The direct native controls above exercise the inherited `Reflect.ownKeys` method.
The historical profile 34 report, the profile 34 adapter using the final selector,
and the profile 35 adapter explicitly selecting profile 34 have identical arrays.

| Full run | Wall time | Attempted cases per second |
| --- | ---: | ---: |
| Profile 34 predecessor | 153.48 s | 248.7 |
| Profile 35 | 153.37 s | 248.8 |
| Profile 34 on the new adapter | 150.87 s | 253.0 |

The wall times describe these runs, which overlapped with other local work.
All official and diagnostic report commands exited with code 1.
The exclusion ledger review is pending.

## Native checkpoint and fuel controls

The [native invocation tests](../../tests/reflect_invocation_oracles.rs) execute all
twelve direct Script rows, compare the shared locked method descriptors and check
ten native constructor families with a distinct new target.
The borrowed getter, callee and constructor run with their own defining compartment.
The [SQLite checkpoint fixture](../../tests/reflect_call_checkpoint.rs) reads the
[frozen profile 34 bytes](../../tests/support/reflect-call/README.md) in a new process.
Ordinary and retained replays reproduced the original 330 and 1,622 guest credits,
including the saved `Reflect.ownKeys` identity.
The tests also verify distinct tuples, new native names and rollback of a failed list
acquisition with staged output and jobs.

An independent run of the profile 35 native host used 194 credits for setup,
145 for settlement and 57 for verification in the bare SQLite fixture.
A one-credit-short attempt at each of the first two phases rolled back.
The retries produced the same revision, ordered output and final verification.
A fresh retained-checkpoint import delivered byte 67 using 832 credits, matching an
independently seeded SQLite control.

## Archived native replay

The profile 35 release source, adapter, build log and runtime input digests are
under `/private/tmp/pigiron-reflect35-final.q6q88xnd`.
The replay scripts, official and diagnostic reports, and independent controls
are in its `native-test262` directory.
The archived runs used Darwin arm64, Rust 1.91.1 and Node v22.23.4.
The raw reports embed the absolute adapter paths.
Use the archived adapters to reproduce raw report digests on that host.

```sh
run=/private/tmp/pigiron-reflect35-final.q6q88xnd
previous=/private/tmp/pigiron-derived34-final.qdeyf9un
tools="$run/native-test262"
out=$(mktemp -d)
old="$previous/pigiron-test262"
new="$run/pigiron-test262"
inventory="$run/source/rust/pigiron/spec/registries/reflect-call-test262-cases.tsv"
sh "$tools/native-replay.sh" "$run/source" "$corpus" "$old" "$new" "$out" || exit 1
python3 "$tools/native-compare.py" "$out" "$previous/full-34.json" "$inventory" || exit 1
python3 "$tools/native-controls.py" "$old" "$new" "$out/native-controls.json" "$corpus" || exit 1
(cd "$out" && shasum -c "$tools/native-sha256.txt") || exit 1
```

The combined selector digest hashes the runner bytes followed by the policy bytes.

| Artifact | SHA-256 |
| --- | --- |
| Combined selector | `0c404bc1c12d3bfa70b9852846fc43c517bcf156576a73a1b3bd3f99abbf7dab` |
| Profile 34 adapter | `5702e6b54d5a70234eb118a4dbfd8ce2162f3797061ff620c2e7e20b3a137314` |
| Profile 35 adapter | `877133b9cdd44164de848fb67640c1f10ab4e384d7693e1a685ee0e79a0e657d` |
| `full-34.json` | `c8c6564a72d8156fd4b799bf29a77073b716e6120fa1afccb22ea7a5a1430ecb` |
| `full-35.json` | `9a675d6fc685dff86e7862715c52a8ae50eff56d11f420a45ee0ace6f742665e` |
| `retained-34.json` | `1409e017b8bf5cd3a06b3c81888d26a0e4bad1ee3d488c0fe09c1740c2135ce1` |
| `shard-34.json` | `a79cba85fc2ec1d69ea095b0a5fa57b814cf77872b5a68d067085924dc81b567` |
| `shard-35.json` | `4b3d7e8ba7531777423639eb75b4f3f0745dc6466a4bfde5bdf98b93d2b37c4d` |
| `diagnostic-34.json` | `121fe091259cf392a8dce92d8ac70c513f027074da537e7a2d5c93b25c94324f` |
| `diagnostic-35.json` | `8069e0509ff8a85d2bc20d2fd9760b9effc71e932de51378d92c8b3c8d8e0110` |
| `native-controls.json` | `1562fd28cf7e349d70a169698ac194a448906a5316af7353dcc8fd37a0fff17e` |
| `changed-ids.tsv` | `d4174a7d771f66837225392bfbb6cc70e1a2094305182c801e7d90f21c7a9b2f` |
| `focused-ids.tsv` | `1eb3c27cb1be645319d13d446d611fcab87a570880d2eeb71df2ac599276fa4a` |

## Full native Rust suite

The complete serialized native suite passed 797 tests with 21 ignored entries at
revision `af450f7bece3550de08727a59e08a6bc9714dc53`.
The SHA-256 of its output is
`fbee4b559316e660d1c2694a4dc06e8d212784f1b1d98adb4f86c54ee31c9cb7`.
A cold SQLite lookup at 1,024 and 1,000,000 object keys used 134 logical point reads
covering 7,143 bytes, 116 SQLite records covering 7,356 bytes, and 68 guest credits.
Each result had the expected object identity and marker, with zero full-scan steps.

After the full native run, headless Chrome 158 restored the native checkpoint.
The native host also restored the browser checkpoint.
Both directions matched the native SQLite controls through rollback, retry, settlement
and verification. Settlement consumed 145 credits and verification consumed 57.
The retained call consumed 832 credits and published byte 67 in both directions.

| Supplementary artifact | SHA-256 |
| --- | --- |
| Native transfer host | `f5b95fdab3bec3fbdb5a927e42884c86165a9dfafc7210bac1f50353c9931c49` |
| Wasm transfer host | `f43faff09c432808150923d98d41b5f3c54c6c24c57cf5f88bffef849fdaa1c2` |
| Ordinary Chrome transfer log | `f11a93404b68571b7eca336d1f325e4c0d58189dfbda979435ebcf3b849bb4e0` |
| Retained Chrome transfer log | `a9ba42df3456d07c67d592fae9b22958f45ad7c91da02ab4913a3f59c3e4c312` |
