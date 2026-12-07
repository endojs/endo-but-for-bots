# Trial combined mapped grammar for Boolean false, logical NOT and typeof

A disposable release build at engine revision `541abc303d96f09ea3c7446183e76305d7b62ae9`
extended the combined verifier for strict context-1 Scripts by three ordinary value
instructions.
The [grammar proposal](../../../../spec/registries/native-aot-combined-values.md#boolean-and-typeof-trial-proposal)
records the transfer rules and the compatibility decision that a production rollout needs.
The isolated build uses a private trial discriminator and leaves the published profile numbers
and production loaders untouched.

## Pinned Test262 results

The [emitted-instruction trace](../strict-weak-mapped-sites/first-sites.tsv) identified 87
historical combined metadata refusals at `FALSE`, 28 at `TYPEOF`, and four at `NOT`.
The trial recompiled all 217 previously refused subjects from their original source bytes.
It admitted 108, bringing combined mapped admission from 85 to 193 of 302 subjects.

| Historical first refusal | Candidates | Newly admitted | Passed | Guest Test262Error | Other guest throw | VM refusal |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| FALSE | 87 | 76 | 36 | 36 | 4 | 0 |
| TYPEOF | 28 | 28 | 17 | 11 | 0 | 0 |
| NOT | 4 | 4 | 0 | 0 | 3 | 1 |
| Other | 98 | 0 | 0 | 0 | 0 | 0 |
| Total | 217 | 108 | 53 | 47 | 7 | 1 |

The [per-subject ledger](growth.tsv) records the 109 remaining metadata refusals, each
newly admitted artifact identity, every execution verdict, and all settled receipts.
All 108 newly admitted subjects ran with the original trusted harness.
The [verified include ledger](harness.tsv) includes the exact `propertyHelper.js` Git blob
`0acccfe87f0c40c94c1d43c315c2d8f1e35d7b52`.
Of the 51 new admissions using that exact include, four passed and 47 raised a guest
`Test262Error`.
There were zero harness initialization, child-creation or grant failures among the 108.
The repeated [exception diagnostics](growth-throws.tsv) record locked descriptor
expectations such as `length descriptor should be configurable`, along with seven guest
`TypeError` outcomes for weak key, value or token arguments.
The one VM refusal remains
`Operational(Refused("collection-constructor:weak-symbol-oracle-version"))`.

## Compiler-free execution and compatibility controls

The original [combined execution harness](../strict-weak-mapped-execution/README.md)
retains the pinned Test262 bytes, the V2 weak-collection catalog behavior, the trusted
profile-5 context-2 drivers, the occurrence-1 grant and the ordinary guest
`child.evaluate` path.
The fixture compiles the packet and exports code, symbols, envelopes and the original
UTF-16 units needed to bind authority.
A separate executable built from the VM package opens the packet in a fresh process.
Its [normal dependency graph](consumer-tree.txt) has no compiler, runtime crate or XSnap.
The exact verdict and every settled receipt and artifact identity agreed with the
ordinary harness for all 108 subjects, with the same classified VM refusal.
The [controls](growth-controls.tsv) replayed false literals, logical not, bound and
unbound `typeof`, a Test262 assertion throw, and a subject granted only to occurrence 2.

The old combined 302-row execution ledger and controls reproduced byte for byte in the
trial build.
The historical rooted and combined producers also reproduced all 109 admitted wire hashes
and the prior refusal messages across 604 source and profile combinations.
The [legacy wire totals](legacy-wire-verdict.tsv) and the two existing release tests in
`native_aot_combined_ordinary` passed.
The prototype keeps the original profile-5 verification entry unchanged.
It returns the ordinary `Incompatible` verdict on the trial envelope.
This packet covers fresh compiler-free process reads of the new wire artifacts.
The [separate durable witness](durable/README.md) covers a cold SQLite checkpoint and
reattach using the same provisional grammar.

## Reproduce

Use a corpus with the exact subject and harness Git blob hashes recorded in the pinned
weak roster at Test262 revision `be13516fb6441b950ba8a3df97eb34062c186972`.
For the retained subject export with a different `propertyHelper.js`, put the pinned
include and the other four verified includes in a disposable corpus overlay.
Use the same `test/` tree.
The runner checks all five identities before executing the trial.
The recorded build used Rust 1.91.1 with the existing deterministic math feature on
aarch64-apple-darwin.
Use a repository clone with the pinned engine revision and an offline Cargo cache.

```sh
bash reproduce.sh /path/to/exact-corpus /path/to/new-output
shasum -a 256 -c SHA256SUMS
```
