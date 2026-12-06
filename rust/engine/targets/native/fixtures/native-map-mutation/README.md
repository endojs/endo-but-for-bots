# Independent Number Map witnesses

From the repository root, replay with a standard Node runtime.

```sh
cd rust/engine/targets/native/fixtures/native-map-mutation
node oracle.mjs | diff -u expected.json -
shasum -a 256 -c SHA256SUMS
```

The source of expectations is the M4P2 edit draft and the public Map and indexed publication specs.
`fixtures.mjs` runs ECMAScript Map operations using Node as a semantic reference.
Port the Map bodies to the actual loaded guest program, replacing the Node assertions with fixture
outputs or guest assertions. The harness compares those observations against `expected.json`.
The sparse source-seam reference sorts and filters live rows. The labeled mask endpoints are
literal draft vectors, separately observable from the returned successor.
The boundary strings assume that the reserved terminal value is the maximum nonnegative SQLite
i64. Bind that choice in the profile before running a qualifying terminal test.
For a touched damaged ordinal neighbor or selected row, expect a fault, unchanged committed state
and no logical result. Fixture injection and observation must use the trial's trusted test boundary.

The scale section is an offline seeding recipe and arithmetic witness.
It generates no million-element array, sorts no large seed and does no full wake scan.
Use an independent copy for each arm. In particular, the gap arm and the replacement/reinsertion
arm each start from the original seed. The latter then publishes a pure clear followed by a separate
insertion. Distinct prior generations in the retained-history arm each have size N and use preceding
disjoint ordinal ranges. To use only nonnegative ordinals, shift every active ordinal and its q/fence
by N times stride times retiredGenerations in that arm. Values and expected successors stay fixed.
The logical q follows the same predecessor across densities. To hold the numeric q fixed as well,
choose seed ordinals 0 through 10 unchanged and widen only the gaps above ordinal 10. Substitute
the resulting ordinal formula when checking locators. Bound the gap length by the approved
publication and overlay limits. If the proposed 1,000-deletion run does not fit, use the same
formula with a declared shorter run and retain the one-seek assertion.

Run point has and get as separate measured wake vectors. The two-operation expected pair is a
semantic convenience. Each call admits one point seek at most. A miss selects no row and cannot
fault a value body. Map-write counters exclude the consumer's independent commit fence.
The harness needs an explicit retained-reference-value arm to prove a selected locator does not
fault the referent body before ordinary guest use. Fixed-width scalar rows alone cannot show it.
Present undefined is tracked separately through has. Direct JS values cannot certify which VM
numeric slot encoding the loader chose. Confirm distinct NaN bits and Integer/Number slots at seed
admission when exercising the representation controls.

In the rollback arm B's modeled effects correspond to a test-boundary observation before forced
nested-job failure. Observe the durable old rows until publication and compare the final frontier,
receipt binding and byte occurrence order with a funded reference using the same grouping.
Use a shadow cursor probe or trusted nonmutating observation for the intended prefix lower bound.
The oracle assigns neither committed tokens nor occurrence identities. Check the occurrence ordinal
and that reopen recovers the exact token and ordinal from the proof; cross-history tokens may differ.
Do not dispatch the provisional bytes. Repeat the point arm without cursor persistence by
omitting the cursor operations. Process kills, lease conflict and lost acknowledgement require the
external trusted consumer harness.

Map-only raw values are proposal values. Full-program raw and whole receipts, failure injection,
reopen identity, host budgets, seeding and raw refusal ordering depend on the finalized profile
and consumer harness. This oracle does not measure any of them.
