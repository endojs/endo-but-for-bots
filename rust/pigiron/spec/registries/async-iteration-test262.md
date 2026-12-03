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
