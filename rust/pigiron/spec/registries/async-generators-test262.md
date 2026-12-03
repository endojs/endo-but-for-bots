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
