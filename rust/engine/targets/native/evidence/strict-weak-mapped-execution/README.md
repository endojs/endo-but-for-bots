# Mapped execution of the strict weak Test262 roster

At engine revision `541abc303d96f09ea3c7446183e76305d7b62ae9`, a shared native
VM ran all 85 of the 302 pinned subjects admitted by the combined context-1
profile.
Of those 85, 63 returned normally, 18 threw a guest exception classified by the
trusted driver, and four refused during VM execution without a settled receipt.

| Built-in | Verified files | Pass | Guest throw | Execution refusal | Producer metadata refusal |
| --- | ---: | ---: | ---: | ---: | ---: |
| WeakMap | 141 | 29 | 10 | 3 | 99 |
| WeakSet | 85 | 11 | 4 | 1 | 69 |
| WeakRef | 29 | 9 | 2 | 0 | 18 |
| FinalizationRegistry | 47 | 14 | 2 | 0 | 31 |
| Total | 302 | 63 | 18 | 4 | 217 |

[The per-file ledger](subjects.tsv) contains every Test262 Git blob identity and
outcome.
The 217 producer refusals occurred after strict Script compilation and before
envelope creation.
Combined metadata derivation returned `Incompatible` for 133 and `Malformed`
for 84.
The four execution refusals were
`Operational(Refused("collection-constructor:weak-symbol-oracle-version"))`.
There were no catalog, trusted setup, child creation or driver-admission failures
among the 85 admitted subjects.
The 81 settled receipts measure the trusted evaluation delivery, including
the mapped work and the driver's classification and status record.

## Child and harness

The [child delivery registry](../../../../spec/registries/native-aot-child-delivery.md)
provides the shared boot, guest-created child, exact source binding and immutable
pregrant used here.
The probe assembles and runs the original `sta.js`, `assert.js` and any declared
include in the trusted shared root.
It uses the historical setup separators and trailing `void 0;`.
The shared native boot is already locked when this preload runs.
The VM performs the preload before the child history is initialized.
A verified context-2 root entry creates a guest `Compartment` and supplies the
original harness callables via the ordinary globals option.
These callables keep their defining root environment in the shared realm.
The pinned subject itself is a separately verified strict Script with a V2
context-1 binding and a grant for child creation occurrence 1.
A second verified context-2 root entry calls the ordinary `child.evaluate`
with the original subject string.
The probe checks equality between the VM-visible string and the source used to
build the mapped artifact.
Catalog and both roots share the default cold verification budget.
The probe uses a fresh machine and catalog for each subject and finite fuel,
dispatch, slot, chunk and output limits.

The sample `WeakMap/prototype/get/returns-undefined-with-object-key.js` contains
two original `assert.sameValue` calls and passed at 20,898,104 raw fuel.
The [controls](controls.tsv) use the same harness and child path.
A separate synthetic subject calls `assert.sameValue(1, 2)`.
The driver caught an object whose constructor matched the original
`Test262Error` callable at 24,566,080 raw fuel.
The other control presents the same pinned WeakMap source with its grant scoped
to child occurrence 2 while evaluating in occurrence 1.
The driver caught the exact `EvalError` with message `source not admitted`
at 5,983,696 raw fuel.

The mapped sweep shares the pinned corpus and strict subject goal with the prior
[standalone D2 run](../strict-weak-builtins/README.md).
The D2 run used a standalone VM, installed its test host, and ran setup before
lockdown.
This sweep supplies the verified harness callables through a trusted root and
does not install the D2 test host.
The 58 subjects declaring `propertyHelper.js` all refused at profile metadata
derivation.
The available source export's `propertyHelper.js` differs from its pinned blob.
Every include used during an actual setup independently matched the archived
identity.
## Rooted execution

The same release build also ran every one of the 24 previously
[admitted rooted subjects](../strict-weak-mapped-admission/README.md).
The [rooted ledger](rooted-subjects.tsv) checks each UTF-16 artifact SHA-256 against
the rooted admission ledger and records its individual combined outcome.

| Built-in | Rooted subjects | Pass | Guest throw |
| --- | ---: | ---: | ---: |
| WeakMap | 10 | 6 | 4 |
| WeakSet | 6 | 5 | 1 |
| WeakRef | 6 | 5 | 1 |
| FinalizationRegistry | 2 | 2 | 0 |
| Total | 24 | 18 | 6 |

The rooted arm uses a V2 rooted catalog containing a profile-3 context-1 subject.
Both trusted context-2 entries are separately admitted profile-4 root drivers.
Both arms execute through the public native child-delivery schedule.
They share the pinned harness setup, source preload, per-open verification budget,
exact source binding, occurrence-1 grant and guest `child.evaluate` path.
Rooted deliveries use the public root-driver entry, which accepts fuel and output
limits; the runner checks their settled dispatch counts against the observation ceiling.
A separate process deadline bounds each run.

The original combined setup driver is incompatible with the profile-4 grammar.
In the rooted version the same Boolean option is computed by `1 === 1`, and the
evaluation driver keeps its status in a one-byte typed array.
The [rooted controls](rooted-controls.tsv) exercise the original setup refusal,
the pinned source with its grant scoped to occurrence 2, and the original
`Test262Error` assertion constructor.
The short rooted driver differences affect the receipts.
The comparison concerns each subject's completion and guest exception fields.

## Observed guest exceptions

A separate diagnostic replay captures the guest exception's `constructor.name`,
`name`, and `message` in the trusted driver.
That replay reproduced all 18 combined throw classifications.
For the six subjects also run under rooted admission, all three fields matched
the combined replay exactly.
The [per-subject diagnostics](combined-throws.tsv) retain the original source hashes
and exception text.

| Count | Guest constructor | Observed message | Finding |
| ---: | --- | --- | --- |
| 4 | `ReferenceError` | `get $262: undefined variable` | Missing Test262 host binding |
| 2 | `TypeError` | `set set: not writable` or `set add: not writable` | Locked prototype assignment |
| 11 | `TypeError` | `key: not an object`, `target: not an object`, or `value: not an object` | Weak operation rejects the symbol argument |
| 1 | `EvalError` | `source not admitted` | Dynamic code admission refusal |

The [synthetic controls](diagnostic-controls.tsv) separately exercise the absent
`$262` binding, the two prototype assignments, and insertion of a fresh symbol
under the same driver and grant.
A mapped subject containing only `new Function()` produces the same `EvalError`
as the admitted `adds-value-different-callbackfn.js` subject, which calls
`new Function()` while constructing one of its callbacks.
These observations cover fresh in-memory native child delivery.
Persistence, additional Test262 host semantics, and the unresolved language
outcomes remain outside this packet's qualification.

## Reproduce

Use Test262 sources matching the [archived roster](../strict-weak-builtins/runs.tar.xz)
at corpus revision `be13516fb6441b950ba8a3df97eb34062c186972`.
The archive SHA-256 is
`32fbc751d20c47ff49cf84287d7f832465239246c46a35e754ecd531de5291ca`.
The recorded sweep used the same verified subject-source export as the
[admission sweep](../strict-weak-mapped-admission/README.md).
The driver checks the Git blob hash of every original subject and each harness
file before using its bytes.

The recorded build used Rust 1.91.1 on aarch64-apple-darwin.
Run from an Endo clone with an offline Cargo cache, and set `packet` and
`corpus` to absolute paths for this packet and the Test262 source tree.

```sh
scratch=$(mktemp -d)
git archive 541abc303d96f09ea3c7446183e76305d7b62ae9 rust/engine rust/endo/xsnap |
  tar -x -C "$scratch"
cd "$scratch/rust/engine"
mkdir -p ironhorse-runtime/examples
cp "$packet/mapped_weak_test262.rs" ironhorse-runtime/examples/
cargo +1.91.1 build --release --offline --locked -p ironhorse-runtime \
  --features ironhorse-vm/deterministic-math --example mapped_weak_test262
python3 "$packet/run.py" targets/native/evidence/strict-weak-builtins/runs.tar.xz \
  "$corpus" target/release/examples/mapped_weak_test262 "$scratch/results" \
  --rooted-admission "$packet/../strict-weak-mapped-admission/subjects.tsv" \
  --diagnose-combined
for ledger in subjects controls rooted-subjects rooted-controls combined-throws diagnostic-controls; do
  cmp "$packet/$ledger.tsv" "$scratch/results/$ledger.tsv"
done
```
