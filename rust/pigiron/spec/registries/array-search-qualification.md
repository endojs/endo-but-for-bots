---
id: array-search-qualification
kind: registry
target: rust
depends: [array-search, object-enumeration-qualification, script-array-reduction, script-reflect-call, proxy-native-profile, heap-point-records, checkpoint-store, test262]
affects: [ARRSEARCH-INTRINSIC-1, ARRSEARCH-ENTRY-1, ARRSEARCH-START-1, ARRSEARCH-VISIT-1, ARRSEARCH-EQUAL-1, ARRSEARCH-WORK-1, ARRSEARCH-REPLAY-1]
---

# Native Array search qualification

## Development boundary

Use profile 64 as the immediate baseline for the [profile 65 candidate](../nodes/array-search-native65.md).
Profile 63 remains the historical corpus baseline.
Its native Array traversal in `src/vm/array_methods.rs` already uses one captured
`u64` length and live point operations.
The shared Get path and Proxy-aware HasProperty path support separate visits, and
the VM's binary equality path already meters String comparisons and BigInt
equality and validates symbol references.
The legacy `array_like_length` used by join and the Reflect.apply argument-list
collection have narrower bounds with different contracts.
Neither bound applies to search.
An early match near 2^53 − 1 should complete with a small grant.
A long range with no match should consume its grant in order without allocating
a list or materializing holes.

Qualify standalone manifest v31 independently of native in-memory guest vectors.
Authenticate the exact profile 65 tuple before native persistent admission.
Carry existing syntax, bytecode, Value and point layouts forward, and authenticate
the profile, source digest, wire, checkpoint, work schedule and manifest in
their existing roles.
Provision the successor expressly on an empty lineage, or reopen an authenticated
successor lineage.
Base SQLite reopen qualifies persistence on this native development route.
Consumer enrollment, typed transfer, browser parity and release selection each
require their applicable qualification and admission before use.

A complete release still requires the frozen Array `Symbol.unscopables` object
with its ES2025 inventory, including `includes: true`.
Use the release inventory for that surface. The method trio is a separate
native development increment.

## Candidate work

Use the following sequence for the opt-in profile 65 candidate.
Verify the counts and pre-debit boundaries using independent VM probes before
accepting the native implementation.

| Phase | Work and stop boundary |
| --- | --- |
| Entry | Ordinary Call, box, Get length, ToNumber and ToLength each use the inherited Array reduction path in order. No search-specific debit after a zero length. |
| Start | When the algorithm converts a second argument, use inherited ToNumber, including its coercion calls and width charges. On success take one credit before truncation and start calculation. Use the ordinary undefined argument default for omitted forward search. Omitted backward search derives its start by bounded subtraction without conversion or a separate debit. |
| Candidate key | Take one credit before creating the decimal key and performing the first indexed operation on every reached candidate, including holes. |
| Presence | For the index methods use the inherited Array reduction HasProperty schedule, including the metered prototype edges, trap calls and invariant work that are reached. |
| Value | Use the inherited iterator Get schedule, including its one credit before lookup, metered prototype edges and guest calls. Includes takes this path for every reached index. Preserve underlying value materialization and read charges. |
| Compare | After successful Get take one credit before equality. Apply the inherited strict equality width and reference validation sequence, also for includes. Two Strings cost one per started 64 UTF-16 units of the shorter string. Two BigInts cost two plus the sum of their canonical payload byte lengths. Use the inherited reference-validation costs wherever reached. Width charges precede payload comparison, independent of an early mismatch. |
| Stop or advance | No additional charge for bounded cursor movement, primitive result or exhaustion. A miss from the start calculation never probes an index. An early match or abrupt completion performs no later visit. |

Keep a retained receiver, captured length, bounded cursor and access to the
original search argument under the invocation's existing local state bounds.
Borrow the search argument from ordinary Call's retained arguments through
nested hooks.
If the chosen implementation makes an additional operand copy, account for that
work in the schedule before persisting it.
The working charges assume no additional search argument copy.
Prototype path and reentry storage use existing depth and scratch bounds.
Count fuel and physical reads independently on sparse and lazy fixtures.
Even a virtual hole must take the appropriate live property operation and debit.
A scalar own hit on a null-prototype receiver takes three credits after the
start phase: one for the candidate key, one for Get and one for comparison.
For the index methods the own presence hit needs no prototype edge.
A null-prototype hole costs two credits for an index method, the candidate key
and terminating prototype edge, with Get and comparison suppressed.

## Required guest vectors

| Vector | Input and expected observation |
| --- | --- |
| AS-01, shape and ordinary Call | Test direct calls and borrowing through Reflect.apply, stable lookup, distinct identities, own-key order, name, length, locked descriptors and nonconstructibility. Check native function prototype inheritance, bound receiver and bound argument handling. A length getter should observe the retained receiver. Confirm absence and unchanged dispatch of neighboring methods on the predecessor. |
| AS-02, receiver and length | Use null, undefined, primitive String with a supplementary character, Number and Boolean, admitted boxed domains, ordinary and null-prototype objects, Array, callable receiver, Arguments and Uint8Array. Check UTF-16 unit indices, single live length Get and single conversion, negatives and fractional lengths, NaN, explicit undefined, positive infinity and above-cap length, plus Symbol and BigInt length failures, including length coercion returning 1n. The zero length case ignores a second argument that would throw if converted. |
| AS-03, start and conversion order | Use omitted and explicit undefined lastIndexOf on `[7, 0, 7]` and expect 2 and 0. Cover NaN, −0, ±Infinity, ±Number.MAX_VALUE, negative fractions, length, length minus one, −length and below −length in both directions. Length Get and coercion precede the fromIndex number-hint hook. A throwing length conversion suppresses fromIndex. Symbol or BigInt fromIndex throws for positive length, including when returned by a hook. Assert a sentinel error from fromIndex suppresses indexed operations. A poisoned third argument is evaluated by the caller and never coerced by search. |
| AS-04, values and holes | Check hole versus explicit undefined with both directions. Include an inherited nonenumerable undefined, NaN, both signs of zero, distinct and identical object and function references, distinct and identical symbols, a BigInt pair with equal magnitude, Number versus BigInt, and lone surrogates. Give the search value a throwing coercion hook and verify only identity decides object matches. Any later throwing getter remains unvisited after a successful match. |
| AS-05, live properties and reentry | An inherited getter mutates length, deletes and replaces later properties, changes the prototype and reenters on the same receiver. Trace both directions and verify every reached property is subsequently read from the live graph with the original receiver. Use a Uint8Array at an indexed lookup level whose terminal miss masks a higher value, and compare includes(undefined) with both index methods. |
| AS-06, Proxy order and failure | On Proxy receiver and on Proxy prototype trace length Get, conversion, and each has and get trap by key, receiver, and direction. Have a has trap delete a configurable property and return true so Get observes the change. Have another return false and verify Get is suppressed for each index method. Includes invokes only indexed Get. Cover an abrupt has, an abrupt Get, revocation between has and Get, and invariant TypeErrors for a hidden fixed property and a mismatched Get of a fixed data property. Preserve the first failure and the exact earlier guest events. |
| AS-07, mathematical bounds | At length 9007199254740991 place matching data at keys `4294967296` and `9007199254740990`. Use forward starts at those keys, and backward start from the end with omitted fromIndex, +Infinity and −1. Check exact keys and Number return indices, an over-cap length clamped to the same bound, a forward start at captured length producing no indexed access, and a backward run below zero with no access to a negative key. |
| AS-08, deterministic work | On a single hit, a hole, inherited hit, Proxy trap, wide pairs, dense miss and very large sparse range compare exact and one-short grants at each reached debit. Include String width boundaries 0, 1, 64 and 65 and different BigInt widths. Compare backing/cache states and enlarge unrelated heap state. Record point-read counters to demonstrate bounded prefix work, including zero indexed reads on empty and out-of-range paths and no unrelated payload scans. |
| AS-09, rollback and retry | A conversion, getter or trap writes guest state before a later debit fails, emitting output or queuing a job where available. Verify the failed delivery rolls back its changes, output, jobs and replay frontier while accepted deliveries stand. Retry from the same checkpoint under a sufficient grant and compare with uninterrupted execution. Use a caught tagged guest throw as a separate control and check visible effects and no later visit. |

## Required durable qualification

- Provision an empty lineage explicitly on the chosen successor in native memory
  and base SQLite. Save all three intrinsic functions through globals and object
  properties, including one closed over by guest code and one bound to an
  ordinary receiver. Validate direct equality with a fresh intrinsic lookup and
  behavior before commit, after warm reopen and after SQLite cold reopen in a
  fresh process. Check rollback and retry under both base stores.
- Exercise exact tuple and source-digest rejection before execution or publication,
  predecessor artifacts and lineages, forged or misspelled native references, and
  new names through an earlier manifest. Check SQLite's first normal lazy reads,
  including values reachable only through aliases and hidden slots.
- Qualify each later route independently. For typed transfer, require exact
  originating tuple authentication and whole-image reference validation before
  publication, and verify imported aliases and a subsequent invocation. For
  consumers, apply their independent enrollment and format checks. For browser
  parity, run the same strict witnesses, work boundaries and admitted storage
  traces on the browser adapter.

## Pinned conformance accounting

Inventory the strict variants under each exact path
`test/built-ins/Array/prototype/{indexOf,lastIndexOf,includes}/`
from Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`.
Preserve pinned body bytes, source hashes, frontmatter and original include order.
Retain per-variant baseline and successor results from a common selector, with
the native adapter identity and exact authenticated runtime tuple in evidence.
The retained baseline adapter SHA-256 is
`ff5cbcecb15235a348cb94c230f96035367b0a80e9d0191c27697099185da51b`.

The full original-harness profile 63 report recorded the following outcomes in
those directories. All 427 execution-scope cases stopped at harness script 1
with TypeError before a prescribed include or test body.
All excluded rows in these directories were sloppy variants.
The corpus tree SHA-256 is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`
and the selector SHA-256 is
`d8c1d4d4f482f4a0202a53cec731f1f2d53d29e337d6b704ac7b1b8a031d2f9d`.
The local report SHA-256 is
`6a0e96f7322c67fb2d06c8f2844d7adb84ab273e9ba26e311a66a6b830eaa6e2`.

| Directory | Strict original harness errors | Excluded sloppy rows |
| --- | ---: | ---: |
| indexOf | 200 | 201 |
| lastIndexOf | 197 | 198 |
| includes | 30 | 30 |

Use the unchanged original harness for official accounting.
Where it stops before a body, retain the original classification and use a
separate labeled own-method diagnostic to expose body behavior.
Use native guest vectors for cases blocked by lockdown, missing Test262 harness
dependencies, and deterministic work and persistence properties.
Record every remaining failure by first blocking operation, including those
outside the three methods, without reducing the release denominator.

Rerun the three existing Promise development controls
`allSettled/reject-element-function-property-order.js`,
`allSettled/resolve-element-function-property-order.js`, and
`any/reject-element-function-property-order.js`.
Their pinned bodies call Array.prototype.indexOf after collecting function
property names.
All three failed with TypeError on the profile 63 own-method diagnostic.
Recheck the entire Promise diagnostic shard on profiles 64 and 65 and account for each
changed result independently from original-harness results.

## Native profiles 64 and 65

The [per-case ledger](array-search-native65-cases.tsv) accounts for all 427 selected
strict originals under the three Array search directories. Both versions stopped in
the original harness at its inherited `toString` assignment on every case.
The separate own-method diagnostic changes this one harness definition.

| Native profile | Diagnostic passes | Runtime failures | Harness errors | Wall-clock timeouts |
| --- | ---: | ---: | ---: | ---: |
| 64 | 15 | 393 | 19 | 0 |
| 65 | 338 | 68 | 19 | 2 |

Of the 68 runtime failures in profile 65, 60 attempted writes to frozen intrinsics.
Four attempted assignment over the frozen inherited `Object.prototype.toString`.
Four referenced an absent global. Nine of the 19 harness errors originated at the
`Function` lookup in `propertyHelper.js`. Ten originated at the `Int8Array`
lookup in `resizableArrayBufferUtils.js`.

The two wall-clock timeouts were sparse searches over an Array of length 123,457.
With a 120-second deadline, the unchanged bodies exhausted the adapter's one-million
credit grant. A separate Rust 1.91.1 build of commit `d38894033` changed only that
host grant to 16 million. Under the same own-method diagnostic both completed,
in 31.4 seconds for indexOf and 40.3 seconds for lastIndexOf on Darwin arm64.
The table preserves the original five-second diagnostic deadline.

The 198-case Promise combinator diagnostic advanced from 143 to 146 passes.
Exactly the three function-property-order cases named above changed, each reaching
its original assertions after `indexOf` became available. The scoped RegExp
original-harness shard retained its 83 passes and 147 harness errors.

Reproduce the table with the pinned native adapters and `conformance/test262.mjs`,
`--script-profile 64` or `65`, and `--shard array-search-development`.
Add `--diagnose-own-method` for the separate diagnostic.
The common selector SHA-256 is `c65aaa6203cc6c62c397ca42b093300f31ccb7a45f7f6a6f7160e5ffd9a87442`.
The 64 adapter SHA-256 is `af321d4b947d1b05d6b67b8b7b0adb067bbbd1a2f1ed9ae42e810f2b479a410b`.
The 65 adapter SHA-256 is `3d90953baf26f072509cde4752006f18a6b602b9856c15d4a6a0e0cf24ab2250`.

A fresh build after checkpoint validation changes at `e92961a90` reproduced every
case record in the Array original and diagnostic, Promise diagnostic and scoped RegExp
original reports, including the two timeouts.
Its adapter SHA-256 is `7753046d633706afc33dca71f29aff718cf62820f037e441032c35d2bf5a7d39`.
