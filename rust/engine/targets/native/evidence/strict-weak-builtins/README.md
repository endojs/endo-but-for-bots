# Strict Test262 coverage for weak built-ins

The native D2 delivery entry ran every file in four built-in directories at Test262
`be13516fb6441b950ba8a3df97eb34062c186972`.
The harness ran before lockdown and each subject ran as a strict Script.
All 302 results matched between `94cbc6180` and `b1cf002be`, including exact fuel,
dispatch counts and output counts for the 296 runs that produced a receipt.

| Built-in | Files | Pass | Unexpected throw | Weak-symbol refusal | Unsupported eval |
| --- | ---: | ---: | ---: | ---: | ---: |
| WeakMap | 141 | 97 | 39 | 4 | 1 |
| WeakSet | 85 | 59 | 25 | 1 | 0 |
| WeakRef | 29 | 19 | 10 | 0 | 0 |
| FinalizationRegistry | 47 | 34 | 13 | 0 | 0 |
| Total | 302 | 209 | 87 | 5 | 1 |

Of the 87 throws, 60 subjects passed when rerun without lockdown.
Four of the other 27 used the unavailable Test262 host method `$262.createRealm`.
The remaining 23 throws and five engine refusals exercise symbols in weak positions.
One narrower difference also reproduces with a registered symbol, which is invalid
as a weak key under both profiles.
On native consensus revision `5a4f8dd9d`, after running the trusted harness and locking down,
`new WeakMap([[Symbol.for('registered'), 1]])` and `new WeakSet([Symbol.for('registered')])`
stop the delivery before it produces a receipt.
The corresponding generic iterable constructors and direct `set` or `add` calls throw
a guest-catchable TypeError, run the `finally` block and continue after it.
This diagnostic uses a separate delivery and leaves the table's pass count unchanged.
The roster contained no async or negative tests and required no mode exclusions.
The FinalizationRegistry files exercised construction, registration and unregistration.
Explicit collection and subsequent consumer-requested notification have their own
[persistent-heap fixtures](../m6/large-collection/README.md).

The [reproduction packet](runs.tar.xz) contains the driver, pinned harness and subject
blob IDs, per-file results for both revisions, compiler logs, checksums and instructions
for repeating the comparison with an initialized Test262 checkout.

## Registered-symbol completion and paired SQLite history

The [registered-symbol completion rule](../../../../spec/registries/native-registered-weak-constructor.md)
applies to ordinary native delivery.
The [VM fixture](../../../../ironhorse-vm/tests/native_registered_weak_constructor.rs) primes
the iterator vocabulary before lockdown so the tested arrays reach the dense constructor.
On the historical VM, a registered symbol in that path refused delivery outside guest handling.
On the corrected VM, both dense constructors reach `catch` with a TypeError and continue
through `finally` and past the statement.
An uncaught error reaches `finally`, drains an already runnable job and settles a receipt.
The unlocked XS oracle returned `TypeError:finally:after` for both dense constructors using
Moddable revision `23b4d6b0a65f35209d9118c4c13c6c9b3e68784d`.

The [SQLite fixture](../../../../../endo/tests/ironhorse_registered_weak_constructor.rs) uses
one set of strict Script catalog inputs for both readers.
The historical reader at `276c150ae27ab10b45ea648162e77ea01250d6cd` reopened its published seed,
refused the dense input and preserved the previous head.
The candidate reopened its own seed, staged the caught TypeError and privately replayed it
after a failed successor.
Publication emitted one record with byte `123`, which the cold read also returned from
the recovered guest state.
Both crossed opens failed at the publication-profile gate without changing the database bytes.

Build the SQLite fixture at both revisions with the command below, copying the fixture to the
historical tree.
Each tree needs its pinned Moddable checkout and generated `xsnap` bootstrap assets.
Use separate Cargo target directories or preserve the first executable before building the
second, since Cargo can assign the executables the same filename.

```sh
cargo test --offline --locked -p endo --features native-delivery \
  --test ironhorse_registered_weak_constructor --no-run
```

Run the resulting binaries with two fresh paths under one disposable directory.

```sh
IH_WEAK_READER_ACTION=historical IH_WEAK_HISTORY="$scratch/old.sqlite" \
  "$historical_reader" --ignored --exact paired_reader
IH_WEAK_READER_ACTION=candidate IH_WEAK_HISTORY="$scratch/new.sqlite" \
  "$candidate_reader" --ignored --exact paired_reader
IH_WEAK_READER_ACTION=crossed IH_WEAK_HISTORY="$scratch/old.sqlite" \
  "$candidate_reader" --ignored --exact paired_reader
IH_WEAK_READER_ACTION=crossed IH_WEAK_HISTORY="$scratch/new.sqlite" \
  "$historical_reader" --ignored --exact paired_reader
```


## Shared-child catalog selection

The [shared-child qualification](../../../../spec/registries/native-registered-weak-constructor.md#qualification)
covers the focused mapped rooted and combined constructor fixtures.
V1 retains the historical operational refusal.
Explicit catalog V2 selects the TypeError completion and uses its own publication profile.
The M3 witnesses cover matching and crossed attachments, metered completion and replay.
The strict Test262 roster above ran through the standalone D2 entry.
