---
id: async-generators-test262
kind: registry
target: rust
depends: [async-generators, script-async-generators-abi, async-iteration-test262, test262]
affects: [ASYNCGEN-QUAL-1, ASYNCGEN-GRAMMAR-1, ASYNCGEN-REQUEST-1, ASYNCGEN-DELEGATION-1, ASYNCGEN-REALM-1, ASYNCGEN-VERIFY-1, ASYNCGEN-RESTART-1, ASYNCGEN-METER-1, ASYNCGEN-COMPAT-1]
---

# Async generator qualification

## Official native inventory

Use the pinned Test262 revision, corpus identity, metadata and selector policy of
[profile 40](async-iteration-test262.md). Take exactly its `successor` rows from
the [unchanged case TSV](async-iteration-test262-cases.tsv).
There are 4,391 unique byte-sorted strict IDs, including 3,847 evaluation cases
and 544 parse-negative cases. The newline-terminated exact-ID list has SHA-256
`b0c6a1657ede49731f99c6b3a496a12d23ec861753c585fbc48cf2e269da4b9d`.
Keep the profile 40, inherited control, exclusion and unclassified subsets intact.
Pass a parse-negative only for the required trusted parser phase and specified
error type. Unsupported-syntax, skipped, timed-out and harness errors are separate
outcomes. Run the original official combined Script. For each exact ID retain
outcome, phase, error type and stable reason. Reconcile every ID against the
predecessor and independently attribute differences.

The [supplementary official audit](async-generators-test262-audit.tsv) freezes
78 additional strict IDs present in the cited full p38 report and absent from
the p40 candidate TSV. Its SHA-256 is `5a97b1f556e28ca6571c1bb14261ab37654884f5811cca860357a75a6dd3f32d`.
Filter that report to strict cases outside all TSV subsets, retaining admitted
outcome categories and identifying an async-generator path/name, explicit
AsyncGenerator feature, or an async-star token pattern in the body. This broad
audit includes class/private methods and name or integrity fixtures, as well
as inherited harness, policy or feature dependencies. Use the ledger rather
than the heuristic to reproduce it. Run these original cases and audit scope
individually. Their outcomes are reported separately from the frozen successor
count. Compare the full official strict runner output for profile 40 and profile
41, and account for every change outside both inventories before selecting 41.

A strict diagnostic twin or direct native fixture may isolate an inherited
harness/policy obstacle. Record the source and the exact original ID, explain
the preservation of assertions and scope, and provide the diagnostic outcome
separately. Do not promote those outcomes to official results.
Run all native controls and compare the qualified native result before
supplementary Wasm parity, which has a separate target and report.

## Independent native qualification

| Area | Required witness |
| --- | --- |
| Grammar and instantiation | Cover declarations, named and anonymous expressions, inferred names, public/private/computed/static methods, super receiver, new.target, line breaks, reversed nesting, and invalid or dead formals. Trace default initialization and prototype lookup before body entry, including synchronous failure. |
| Brand and graph | Test primitive, forged, synchronous and prototype receivers and check asynchronous rejection. Inspect all v17 own-key lists, flags, aliases, ID projection and exact lookup. Compare native function roles, inert call and construction before coercion, and compartment home and shared intrinsic identity. |
| FIFO and time | Queue distinct next, return and throw requests during pending Await and during reentrant getters or resolution. Compare head handoff, immediate versus job ordering, empty completion, receiver continuation, draining Return rejection, repeated Return heads and thenable reentry. |
| Resume and finally | Exercise plain/bare yield and return, explicit return rejection, yields and awaits inside finally, awaited values from Return requests, handler overrides, and nested async loop step/close across both normal and abrupt completions. |
| Delegation | Record exact arguments (initial undefined passed), receiver, next cache, method timing, done and value order, fresh result and raw genuine async values versus sync adaptor unwrapping. Exercise absent return, missing throw with all close outcomes, and failures both before and after reaction registration. |
| Durable proof | Checkpoint each supported mode and every callback provenance, validate input and transfer, allow unresolved ownership at quiescence and compare warm/cold traces and effects. Independently inspect exact point bytes and correlated owners. Mutate brand, private mode, verified origin, frame role, cap, queue ordinal, callback branch, home, owner kind and FIFO index independently, expecting rejection before guest work. |
| Atomicity and work | Exhaust fuel exactly and one-short during append, take, delegate close, selected/discarded reaction transfer, and queue drain. Force failure after taking a head and before settlement publication, then retry from the same input. Compare full record snapshots and count exact-key visits with unrelated points and a long FIFO. |
| Compatibility | Reopen retained profile 40 artifacts and stores in the later runtime under their exact original tuple. Compare results, identity, charges and checkpoint bytes. Reject mismatched grants/artifacts/transfers in both directions. |

Derive native expectations directly from pinned ECMA-262 and predecessor contracts,
separately from implementation, with complete runnable reproduction and evidence.

## Native Test262 qualification result

### Official runs

The native runs used the pinned Test262 corpus and selector policy above.
The qualification runner was frozen with the exact engine source and its JavaScript
dependencies before building the candidate adapter offline.
The original harness and strict Script were sent to both the pristine profile 40
adapter and the candidate.
The own-method diagnostic and selected twins ran separately.

| Official scope | Profile | Passed | Harness error | Unimplemented | Failed |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4,391 successor cases | 40 | 155 | 0 | 4,236 | 0 |
| 4,391 successor cases | 41 | 544 | 3,846 | 1 | 0 |
| 78 supplemental cases | 40 | 0 | 1 | 77 | 0 |
| 78 supplemental cases | 41 | 0 | 76 | 2 | 0 |

All 544 profile 41 passes in the successor shard were parse negatives.
For each, the adapter reported parse-phase `SyntaxError` before running a harness
Script.
The 155 earlier parse passes remained passing.
The 3,846 admitted evaluation cases reached the original assignment to
`Test262Error.prototype.toString` in `sta.js` and encountered the inherited
locked-method runtime `TypeError` during harness evaluation.
The one remaining unsupported case contains a BigInt receiver literal.
In the audit, 75 more cases reached the same harness assignment, one retained the
same harness error, and two stayed unimplemented due to inherited literal syntax.

| Official full strict scope | Passed | Harness error | Unimplemented | Failed | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Profile 40 | 1,888 | 27,486 | 8,761 | 2 | 11,511 | 614 |
| Profile 41 | 2,277 | 31,407 | 4,451 | 2 | 11,511 | 614 |
| Profile 40 on the candidate build | 1,888 | 27,486 | 8,761 | 2 | 11,511 | 614 |

Each full report contains 103,719 exact IDs, including 50,262 strict IDs.
The pristine and retained profile 40 runs reproduce every case row from the
frozen profile 40 report, including adapter replies and metadata.
Exactly 4,310 full-run rows changed, including 389 new parse passes and 3,921 newly
reached original harness errors.
All are identified in the two reviewed inventories.
The inherited controls, previous-profile subset, excluded and unclassified rows
have no changes.
Both official shards reproduce their corresponding full-run rows.

### Diagnostic runs

The own-method diagnostic changes only the inherited `sta.js` assignment to
define an own property with the same function body and descriptor.
The official body and other requested harness Scripts are unchanged.
357 diagnostic outcomes are blocked by `propertyHelper.js`, whose helper bindings
read the unavailable global `Function`.
The diagnostic attribution ledger records individual policy and inherited-feature
dependencies, including attempted mutation of frozen Array, Number and async
iterator prototypes, dynamic function construction, Proxy and source reflection.

| Own-method diagnostic | Profile | Passed | Harness error | Unimplemented | Failed |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4,391 successor cases | 40 | 155 | 0 | 4,236 | 0 |
| 4,391 successor cases | 41 | 4,010 | 304 | 11 | 66 |
| 78 supplemental cases | 40 | 0 | 0 | 77 | 1 |
| 78 supplemental cases | 41 | 18 | 53 | 2 | 5 |

Five scoped twins additionally isolate the inherited obstacles.
They check async-iterator receivers other than the unsupported BigInt case,
private method reflection and invocation, direct and bound nonconstructibility
with the prototype getter tripwire, primitive delegation rejection and
completion, and both name descriptors.
The archived ledger identifies each original ID, records exactly which
assertions the twin retains, and contains the complete input and native and Node
replies.
The complete original lexical-assignment body also runs with the own-method
diagnostic for a direct comparison against Node.

### Reproduction and evidence

The native evidence directory is `/private/tmp/pigiron-async41-qual/frozen`.
It contains the frozen source, dependency and engine input manifests, build
metadata, runner reports, exact per-ID TSV results and attributions, diagnostic
inputs, and SHA-256 checksums.
The verification scripts compare all full-run rows before reporting the
inventory results.

The checked-in runner can reproduce the native reports without the qualification
directory. From the repository root, set `corpus` to the pinned Test262 checkout and
`report_dir` to an existing writable output directory.

```sh
cargo build --offline --locked --release -p pigiron --bin pigiron-test262 --features conformance-cli
runner=rust/pigiron/conformance/test262.mjs
adapter=target/release/pigiron-test262
node "$runner" --target native --corpus "$corpus" --engine "$adapter" --script-profile 41 \
  --shard async-generators-development --report "$report_dir/successor.json"
node "$runner" --target native --corpus "$corpus" --engine "$adapter" --script-profile 41 \
  --shard async-generators-audit --report "$report_dir/audit.json"
```

Omit `--shard` and its value for the complete inventory. Pass
`--diagnose-own-method` only for the separately labeled diagnostic report.
The runner writes the report and returns a nonzero status when cases still fail.
The retained comparison uses the same runner, the frozen prior adapter, and profile 40.

| Input | SHA-256 |
| --- | --- |
| Pinned Test262 corpus tree | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Review policy and runner | `960842806b1d5a677cfbb0d261dda31b95eed9c9adec754d9436f2cee59263f8` |
| Pristine profile 40 adapter | `1e1ff69ddd45401f0c1ad5bfef891284dc55547814a33141dac1a81073f714b4` |
| Candidate native adapter | `36c3c6a089a18bb3af82f20eb745e3638cc63e56d01c2ce7866c4253629f3241` |


## Native restart and queue costs

The native SQLite test settles the same selected generator with one and 256 unrelated
pending generators in the store. Both runs consumed 605 credits, read 1,511 logical
points (56,884 bytes) and wrote 448 logical points. Before publication SQLite returned
1,178 records (58,407 bytes), executed 41,340 VM steps and reported zero full-scan steps.
A 604-credit attempt left every point of the parked checkpoint unchanged.
A fresh process produced the same final points and five ordered outputs as the uninterrupted
execution, which kept setup and settlement in one staging group.
The frozen profile 40 store reopened through the same native binary with 148 credits and
retained its original point digest and output bytes.

## Complete native Rust qualification

At `ecc613d3cb33a87318447b76880a6c9e807bf80c`, the frozen all-features run passed
1,008 tests with 31 ignored entries. The independent native history test had
landed after the staging copy was taken. It passed separately against the same
engine and its exact integration-revision test source, with one ignored subprocess entry.
Together these runs cover all 1,009 passing tests and 32 ignored entries.
Their native log SHA-256 digests are
`dffc5c3096aaed10ae206d50ba6b01f13036b7ef78bdb818dfab402009f2fd21` and
`09cadb1a791340d82947fe4bf000c6b6450acbb916481b07691b8e666a580111`.

The selected Map lookup took 134 logical reads (7,143 bytes), 116 SQLite records
(7,356 bytes), 3,838 SQLite VM steps, zero full scans and 68 guest credits at
both 1,024 and 1,000,000 object keys. The native host fixture consumed
261 credits in setup,
320 on settlement and 47 on verification.
The retained consumer emitted byte 91 at 306 credits.
After native qualification, Chrome 158 reproduced the native results in both
directions of ordinary and retained-consumer checkpoint transfer.
