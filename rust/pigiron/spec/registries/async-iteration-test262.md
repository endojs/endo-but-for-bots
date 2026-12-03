---
id: async-iteration-test262
kind: registry
target: rust
depends: [async-iteration, script-async-iteration-abi, test262]
affects: [ASYNCITER-QUAL-1, ASYNCITER-GRAMMAR-1, ASYNCITER-PROTOCOL-1, ASYNCITER-CLOSE-1, ASYNCITER-REALM-1, ASYNCITER-VERIFY-1, ASYNCITER-RESTART-1, ASYNCITER-METER-1, ASYNCITER-COMPAT-1]
---

# Native asynchronous iteration qualification

## Frozen candidate inventory

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus tree
SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The full native p38 selection has selector SHA-256
`04f46536338252102bd81ec012e3671d9e57ebffea5816f9b9a025c4fae9c43f`.
Its predecessor report is the source of metadata and existing selector outcomes,
with SHA-256 `af719bc5b465625be901d03306cabccb9a1886071b4bb5ac712db773ec4e89d6`.

The [frozen TSV](async-iteration-test262-cases.tsv) has 9,803 variant rows, sorted
by exact case ID, and SHA-256
`0ce44b5d802fe86a6bdf82c53ff054e01dc1afcd00b2835c8a002be4dc7a8d39`.
Its candidate rules cover the exact for-await-of statement directory,
filenames containing for-await-of, the Symbol.asyncIterator directory and the
async-iteration or Symbol.asyncIterator metadata labels. Preserve the selector's
existing excluded and unclassified cases first. Group explicit async generator
dependencies into the named successor family. The remaining actual loop cases
form the profile40 family. The candidate classifier is for enumeration; a runner
must use the frozen IDs and ordinary Test262 metadata to decide which cases to run.
Keep ordinary conformance categories and reasons. The successor heading does
not create an exclusion.

- `profile40` has 404 strict IDs, 376 evaluate and 28 parse-phase negatives.
  Its newline-terminated exact ID list has SHA-256
  `ffa6090add1d9281c531c7e7b1c8d9e3be754f9c0f3361bc44896154d1a9dbae`.
- `successor` has 4,391 strict IDs, 3,847 evaluate and 544 parse-phase negatives.
  Its ID list SHA-256 is
  `b0c6a1657ede49731f99c6b3a496a12d23ec861753c585fbc48cf2e269da4b9d`.
- One independent strict Symbol descriptor case retains `existing-control`.
  The reviewed cross-realm selector still governs the separate cross-realm case.
- 5,005 rows retain existing exclusions, and two retain unclassified status.

Qualify with the exact combined Script, since unrelated native prerequisites and
the strict locked harness can limit individual official cases. Publish outcome,
phase, error type, and stable reason per ID, including any pre-existing harness
incompatibility. A harness error is never an engine pass. An independently
checked strict native twin may diagnose an inherited harness obstacle if it
preserves the assertion and records the official outcome separately.
A parse-negative case passes only for rejection in trusted parsing and the
specified error type. An inherited unsupported syntax result cannot prove that.
Run the entire native corpus under predecessor and new profiles and the
retained predecessor reader through the new runtime. Compare outside the slice
case by case, investigate changes, and preserve the strict selection policy.
Do not infer whole-edition or browser qualification from this milestone.

## Independent native vectors

| Requirement | Probe and expected distinction |
| --- | --- |
| Grammar | Cover all async body roles; loop heads with public/private/super, identifier async, nested rest/defaults, var hoists and strict lexical TDZ; escaped of, lexical collisions, illegal optional chain, dead wrong-context loop, ordinary nested function reset. |
| Lexical state | Close over values from three fresh per-iteration bindings; await in RHS or in a pattern default with a live internal pattern; show that closure made in RHS retains its TDZ identity. |
| Acquisition | Log async getter, sync getter, factory receiver/arguments and next lookup; test an absent/null async method, noncallable, throwing getter, primitive return and throwing next accessor; replace next after acquire and prove the cached call persists. |
| Step | Async next returns object, native Promise or hostile thenable; include throwing then getter, multiple resolver calls, nonobject result, and done/value accessors. True done skips value for genuine async; false done hands a Promise value through by identity. No return getter runs on step failure or exhaustion. |
| Sync adaptor | Check done then value even for true done, fulfilled/rejected values, throwing branded constructor, hostile thenable and primitive immediate result. A rejected yielded value with false done closes the sync iterator once; throwing done/value accessors and true done rejection skip sync close. Named and absent return paths both preserve required job ordering. |
| Turn order | Log caller, siblings and reactions around awaited plain object, settled Promise, thenable, async-from-sync unwrap and close. Assert exact FIFO ordinals and absence of extra host deliveries. Include abrupt PromiseResolve before reaction registration. |
| Close | Matrix of original Throw, Return, labelled Break, outward Continue and same-loop Continue versus return absent/noncallable/throwing getter/call, pending or rejected promise, fulfilled object and primitive. Original Throw wins but observes the required await step; same-loop continue and exhaustion never close. A successful result's done/value accessors never run. |
| Unwind | Combine nested sync and async loops, lexical destructuring failure, try/catch/finally, and labelled outward transfer. Withhold inner and outer return settlement independently. Assert exact order, one close per record, and the replacement error routed into the correct catch. |
| Realm | Check v16 Symbol.asyncIterator identity, frozen descriptor and own-key order in compatible compartments and after reopen. Distinct user symbol/text keys never substitute. Custom iterator prototype is unchanged; no hidden wrapper, handler or prototype reachable from a result or native reflection. |
| Restart | Cross fresh native SQLite process restart between deliveries with pending step, pending adaptor unwrap/rejection, explicit body Await, and pending close. Settle from stored guest authority after reopen. Check exact this, zero arguments, accessor counts, original completion, active Script association, point and owner consumption, fuel, effect IDs and final digest versus warm control. |
| Transfer | Transfer same-profile image in all pending states, then settle; compare cold result and record digest. Forge wrong role, misplaced or missing close point, bootstrapped site bit, wrong home/Code, pending/job owner mismatch, unallowed completion target, foreign handler, truncated Values and oversize counts. Fail without executing guest code or publishing an image. |
| Wire | Pin bytes for at least one new acquisition/step/repeat artifact, all three frame modes, both handler records and both loop slot roles. Mutate the profile or version, target, opcode/context, sink, dead phase, mode or origin, and role bytes independently. Exercise valid and malformed source-less artifacts. |
| Work | Diff work-event traces for exact and one-short fuel by new phase, including handler allocation/discard, string-bearing completion, enqueue of pending vs settled, reloaded close and bounded nested unwinds. Run with unrelated points populated and compare bounded reads. Retry a rolled-back consumer delivery and demonstrate one committed close and one effect. |
| Compatibility | Replay exact previous plain/consumer artifact and checkpoint fixtures using their recorded original reader and the new reader. Audit headers, object identity, frontier and charges. Reject both cross-profile grant/transfer directions and rejection before allocation or publication. |

Use independent native tests and a separately derived record checker before acceptance.
The asserted events come from the pinned algorithms and the established work and delivery
registries. Capture complete before/after records and reproducible commands.
Run browser parity after native qualification if the parent release graph requires it.

## Frozen native results

The same runner and selector replayed the official Test262 corpus with the
historical profile 39 adapter, the frozen profile 40 adapter, and the frozen
adapter explicitly selecting profile 39.
All runs used the ECMAScript 2025 strict Script selector, strict-core-v1
lockdown, Darwin ARM64, Node 22.23.4, and a 5,000 ms per-case timeout.
The selector SHA-256 is
`5e4f3e4873ec9141201fd9e3b1924fa1502225da2c09bec19c349bf8d025af7b`.
The historical full profile 39 report SHA-256 is
`f5bf8580c0bb29e5e994536d6c4d50d8ed3f29e175a9c77d33127cf6765a6068`.

| Official full run | Attempted | Passed | Harness error | Unimplemented | Failed | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Profile 39 | 38,163 | 1,880 | 27,110 | 9,171 | 2 | 64,942 | 614 |
| Profile 40 | 38,163 | 1,901 | 27,486 | 8,774 | 2 | 64,942 | 614 |
| Profile 39 on the profile 40 build | 38,163 | 1,880 | 27,110 | 9,171 | 2 | 64,942 | 614 |

Each full report contains 103,719 exact IDs, including 50,262 strict IDs.
All rows in the profile 39 replay match the historical profile 39 report.
The retained profile 39 selection on the profile 40 build reproduces each
of those complete rows, including the adapter reply, phase and error type.
The 404 official shard rows equal their corresponding full-run rows.

In the focused shard, profile 39 reports 13 passes and 391 unimplemented.
Profile 40 rejects all 28 parse-negative cases with parse-phase SyntaxError
before evaluating a harness Script.
The 376 evaluate cases all reach the original `sta.js`, where the assignment
to `Test262Error.prototype.toString` fails with runtime TypeError under the
locked inherited method rule.
Those cases are official harness errors.
The new profile changes 397 full-run rows, all previously unimplemented.
Of these, 391 are focused, with 15 newly certified parse negatives and the
376 harness errors.
The six outside the shard are strict async-generator `for-await-of` cases named
`async-gen-dstr-{const,let,var}-{ary,obj}-ptrn-init-err.js`.
The initialized destructuring loop heads are rejected at parse time with the
expected SyntaxError before harness evaluation.
The other 4,385 successor rows and all remaining outside-shard rows match
their previous results.

### Own-method diagnostic and independent native controls

The own-method diagnostic keeps the pinned `assert.js` and every requested
include, changing only `sta.js` to define an own method with the same body and
descriptor as the original assignment would create on a writable prototype.
Profile 39 remains at 13 passes and 391 unimplemented.
Profile 40 reports 372 passes, including the 28 parse negatives, 29 harness
errors, and three failures after loading all harness Scripts.
The 29 blocked tests all include `propertyHelper.js`, which first accesses
`Function.prototype` during top-level evaluation of its helper bindings.
The native realm omits the global `Function` constructor, so the include
fails with ReferenceError.
The three `ticks-with-*-iter-resolved-promise-and-constructor-lookup*.js`
bodies attempt to replace the frozen intrinsic
`Promise.prototype.constructor` and fail with runtime TypeError.
The diagnostic does not change official dispositions or selector eligibility.

The [native controls](../../tests/async_iteration_job_order.rs) assert complete
FIFO logs using independent Scripts on the unmodified locked profile.
Genuine async iteration processes plain results with one Await reaction each
(`ns1bn2e`), with no constructor access on the result object or the Promise
passed through as its value.
With Promise results, Await invokes each result's own constructor getter
synchronously and resumes on the same schedule (`nxs1bny2e`).
The sync fallback invokes the yielded Promise's own getter synchronously.
Adaptor unwrap and loop resumption take separate reactions (`nxs12bn34e`).
The latter control observes the guest-accessible yielded Promise getter.
The internal adaptor promise inherits the original locked descriptor, so a
guest cannot install an accessor on that promise.
A fourth native Script verifies the descriptor's original value, its locked
attributes, the prototype replacement error, and the missing `Function`.
The three FIFO Scripts also produce the recorded logs in Node 22.23.4.
The expected ordering follows ECMA-262's
[loop-body evaluation](../upstream/ecma262-async-iteration-body.md),
[async-from-sync continuation](../upstream/ecma262-async-iteration-prototypes.md),
[Await](https://262.ecma-international.org/16.0/#await),
[PromiseResolve](https://262.ecma-international.org/16.0/#sec-promise-resolve),
and [PerformPromiseThen](https://262.ecma-international.org/16.0/#sec-performpromisethen).

The release and diagnostic invocations exit with status 1.
The original evaluate cases and inherited exclusion review keep the official
result nonconformant.

### Reproduction and retained inputs

The frozen run directory contains the exact-ID JSON reports and TSV
comparison, the copied Rust and runner inputs, the build and replay scripts,
the pinned adapter, and both native and Node control logs.
The replay scripts build with `cargo build --offline --locked --release -p pigiron
--features conformance-cli --bin pigiron-test262`, then run the official full
and shard replays plus the own-method diagnostics with the same runner.
The controls use `cargo test --offline --locked -p pigiron
--features conformance-cli --test async_iteration_job_order`.
To reproduce the runner invocations against the retained adapters, pass an
absolute output directory that contains the frozen source and the candidate
adapter to `launch.sh`.
The launcher invokes the native runner both with and without
`--shard async-iteration-development` and adds `--diagnose-own-method` only
for diagnostic rows.
`compare.py` and `successor.py` check the resulting exact-ID reports.
`native-controls.sh` reruns the tests and independent Node controls.
The retained release directory is `/private/tmp/pigiron-async40-qual/frozen`.

The source snapshot is based on `e3c7905ed9940c00c86a6c9e1782c5916c2e080f`.
The profile 39 adapter SHA-256 is
`81696317a2cc080ab3e0c8cbfb30be7352beb754a6819311b750052893c0dd5b`.
The release script publishes the exact executable identified by Cargo.
The manifests preserve the 440 engine inputs, the 20 runner dependency files,
the pinned harness source digests, the per-case results and the checks.
The report comparison checks selector policy and case metadata across profiles
and checks the complete historical and retained profile 39 rows for equality.

| Retained artifact | SHA-256 |
| --- | --- |
| Frozen adapter (`pigiron-test262`) | `1e1ff69ddd45401f0c1ad5bfef891284dc55547814a33141dac1a81073f714b4` |
| Cargo build artifact record (`build.jsonl`) | `bf0f421743931d0be2432e2697db20842c95648808867022532be7cfe337347b` |
| Engine input manifest (`engine-inputs.json`) | `b35b2e0d6b1faf7f07f297012c65366b7ce61c92c58a67558299120298e9dd55` |
| Runner dependency manifest (`runner-modules.json`) | `7b7f63552aadbfccb66b1f6af3e72b97ef54507bcc9df841faddb49a6d754e4a` |
| Full profile 39 report (`full-39.json`) | `44b5b8c645f9093161f972400e5c0f9b9eeb519e0b3f98d65c546c0cb3ebbfc9` |
| Full profile 40 report (`full-40.json`) | `21f2f793fef8942a9e1530ae962504751cc2ecc7af9cee49182a05a930fbe008` |
| Retained profile 39 report (`retained-39.json`) | `cc967c4d8f4b776f79022f56c47334b1b9395a87df8a8ce7b4f8633d96c6a259` |
| Official profile 39 shard (`shard-39.json`) | `00368b70560294c095dc8ad959d899a84833038db70076c10c25d11f1ddd8d17` |
| Official profile 40 shard (`shard-40.json`) | `f8c68e8d6b34c41a79b04546d0a3dc3af8fad2bd0d8ad55e66c7e5c98cb4273f` |
| Profile 39 own-method diagnostic (`diagnostic-39.json`) | `2ec109c74ce6e4a149c17ecd6ec29dd571e908665e1ba5d0429b59f46d17f86f` |
| Profile 40 own-method diagnostic (`diagnostic-40.json`) | `7fd8f58806988a856f45f345ba3f5702657ef863eb6a8ceb6eb49f1d43b3b158` |
| Exact-ID full-run differences (`changed-official.tsv`) | `51076f8b9a90a295aaca7cb9c1e09b8e52cd0a5a1b8ecd230fd319bbe7bcd123` |
| Exact-ID diagnostic differences against the official result (`changed-diagnostic-against-official.tsv`) | `f99e17bd6be6689a05e6eaa402afd21d751191fd7501ee7dc203c00beb2e1f83` |
| Complete replay artifact manifest (`sha256.txt`) | `37eb68dbf0d130ea670a1be3215e91dcdbb8469db4c5302d6af9a02a54df4eba` |
| Native and Node controls manifest (`native-controls-sha256.txt`) | `514adc846cc3002da1bd0ebb9fc9edd863be789dc9dc7bf57918365defda7821` |

## Native SQLite suspension costs

Resuming the selected loop with one and 256 unrelated parked loops took the same
130 credits, 267 logical reads (15,860 bytes), and 214 SQLite records (16,228 bytes).
SQLite executed 8,370 VM steps with zero full-scan steps before publication.
Publishing the two outbound records added one scan step on the pending-output table.
The fixture also restores a pending iterator close after a fresh process opens the store.

## Complete native qualification

The all-features native Rust suite at `2acb0db5c7bbe927f9aac75ea4098f0cd34f1fa7`
passed 986 tests with 30 ignored entries.
The native log SHA-256 is `20cfe9511fd0a5ae3a2d59cec7ffca5b4ffe595c2aa57a59854206f9dd17caf4`.
A fresh SQLite process used exactly 134 logical reads, 116 returned records,
3,838 SQLite VM steps and 68 credits for the selected Map lookup at both
1,024 and one million distinct object keys. Both reported zero full-scan steps.

After the native suite passed, the Chrome 158 roundtrip matched the native SQLite
oracle in both transfer directions. The retained consumer emitted byte
87 at 798 credits.
