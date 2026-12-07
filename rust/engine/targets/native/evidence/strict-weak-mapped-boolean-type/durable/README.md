# Cold SQLite delivery with the provisional mapped Boolean/type grammar

Two independent workers built from `982aacbf0a161671e65feb77636198594f97e030`
used the same public Endo `Program::authorized_child_allocator_collection` and
`DeliveryMachine` API.
The historical worker used the pinned source unchanged.
The provisional worker applied the [disposable verifier extension](../instrument.py)
from the [in-memory grammar trial](../README.md) to the archived engine.
The existing allocator collection publication format and release defaults stayed in use.
These runs used Rust 1.91.1 release builds on Darwin arm64.

## Retained mapped closure and ordered effects

The offline producer compiled the original strict Script source to an artifact and its
exact UTF-16 binding.
The provisional packet uses the trial context-1 grammar, with V2 grants to occurrence 1.
The producer checks that the mapped closure's compiled code contains
`FALSE`, `NOT`, and `TYPEOF`.
The seed and named trusted roots remain profile-5 context-2 artifacts.
A fresh worker uses the already produced packet to create a child, evaluate the mapped
artifact, retain its returned closure in the root, and publish frontier 1.
Later workers reopen the SQLite store and call the retained closure.
The invocation does not call `child.evaluate` again.
The shared runtime recovers the closure and its original child environment from the
committed checkpoint with the matching catalog.

The closure increments the child's counter from 40 and emits the counter with an
observed type marker of 7.
The trusted root appends a second effect after each child call.
Through frontier 4 the outbox is exactly
`[1], [41,7], [2], [42,7], [2], [43,7], [2]`, with tag 7 on each occurrence.
Retried and exact-funded groups share a predecessor and transaction, and match the
transition digest and ordered byte records.
The next cold process observes the committed head and advances the same counter to 43.
Each worker verifies publication IDs, predecessor and committed heads, preserved batch
prefixes and occurrence IDs through the public API.
The [recorded observations](observations.json) retain the raw build, artifact, store
and publication identities.

## One-short retry from a cold predecessor

At frontier 1, the runner clones the closed database for a funded control, an exact
control, and the retry.
All workers stage A and B as two deliveries in one publication group.
The funded control measures B's whole receipt.
The exact control starts from the original predecessor, settles B at that receipt and
publishes without a refusal.
The retry worker stages A, attempts B one whole unit short, and checks that the committed
predecessor stays unchanged and the staged prefix survives reconstruction.
It then retries at the exact budget and publishes the same transition.

| Reader and packet | B raw fuel / whole | One-short settled raw | Prefix replay raw | Recovery units |
| --- | ---: | ---: | ---: | ---: |
| Historical reader, legacy packet | 6,920,232 / 105 | 6,789,160 | 6,920,232 | 457,275,788,110 |
| Provisional reader, same legacy packet | 6,920,232 / 105 | 6,789,160 | 6,920,232 | 457,275,788,110 |
| Provisional reader, Boolean/type packet | 6,985,792 / 106 | 6,854,720 | 6,985,792 | 461,572,338,512 |

Each reconstruction replayed A once.
B settled with zero remaining at exact fuel.
The new mapped code and the historical comparison use different stock compiler output,
so the two packet receipts have separate expectations.

## Historical reader and checkpoint boundaries

The stock reader returned `Incompatible` when asked to verify the new trial wire.
The historical and provisional binaries both produced the same guest results and receipts
for the exact historical packet when each used its own fresh SQLite history.
Their publication profile digests differ because the Endo adapter's build identity
includes the VM source tree.
A provisional reader opened with the historical packet therefore still needs its own
store profile.
The pinned stock executable remains the path for the measured historical history.

Five crossed combinations refused with `SignatureMismatch` at SQLite open.
When the harness explicitly supplied the actual stored profile to SQLite, the public
adapter refused the mismatched delivery program with `incompatible native publication
open mode`.
Each refusal preserved the closed database bytes and sidecar set.
The witness covers the retained mapped closure and its ordered output in this history.
It leaves migration and other saved execution shapes, including suspended continuations,
for separate qualification.

## Reproduce

Use an Endo checkout with the pinned Moddable submodule, the generated XSnap bundles,
Rust 1.91.1, Python 3 and an offline Cargo cache.
The script creates an outside-repository archive and builds both workers.
Only the archive is instrumented.
The replay compares stable observations with the retained record.
It independently verifies fresh commit-token relationships and hashes within each run.

```sh
bash reproduce.sh /path/to/endo-checkout /path/to/new-output
shasum -a 256 -c SHA256SUMS
```
