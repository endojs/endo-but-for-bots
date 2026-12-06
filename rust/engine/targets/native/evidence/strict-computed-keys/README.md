# Native locked strict computed-property Test262 comparison

This is a targeted M0 language comparison with Test262
`be13516fb6441b950ba8a3df97eb34062c186972`.
It compares the parent `10f697a8bdfde04abbb584f0045f4282ae1258f0` and the
computed-key product pin `56b88a88ce1a02035f2a5c4f56fc1f611c349022`.
Both run the same native D2 delivery schedule with deterministic math.
No site instrumentation or source edits are applied to either runtime.

## Shipped runner and scope

`endot-ih -l` (or `--ses-mode l`) selects genuine native lockdown.
This is independent of `--prelude`, which supplies a JS shim.
`ironhorse-262/src/xst.rs` separates the setup and subject scripts, and
selects strict/sloppy cases using Test262 flags.
Its CLI does not offer an unconditional strict-variant-only run, and its
Test262 execution path does not arm the native D2 delivery schedule.
The documented native whole-tree ratchet used SES mode `none`.

This probe reuses the shipped frontmatter parser and the VM's Test262
host, with a fresh VM for each subject and diagnostic. It does not run the
XS oracle. It follows the native TypedArray conformance test precedent
with a separate setup and armed subject.
It compiles the original harness scripts (`sta.js`, `assert.js`, and every
declared include) together as a trusted setup script.
After the harness returns, a separate script calls the VM's native
`lockdown()`.
A separate control tests both a frozen `Object.prototype` and strict
function receiver semantics on each binary.
The probe then compiles the exact original subject bytes as a strict Script
using the strict compiler parameter and delivers it via the native D2 entry.
It makes no edits to Test262 subjects, including cases that deliberately
mutate intrinsics.
Only the setup and error-type diagnostics use unarmed VM execution.
The probe measures no store, replay, cross-profile, or effect publication behavior.

The roster is all direct JS files of the following Test262 directories and
filename groups, with no verdict-dependent filtering:

- `test/language/expressions/property-accessors`, `assignment`, and `delete`.
- `test/language/expressions/object` direct filenames containing `computed`.
- `test/language/expressions/super` direct filenames starting `prop-expr-`.
- `test/built-ins/Reflect/set` and `test/built-ins/Reflect/defineProperty`.

The roster intentionally includes static cases in these groups.
It includes ordinary read and write coercion through string hints and
`Symbol.toPrimitive`, evaluation order before writes, and overwriting,
deleting and defining properties on ordinary objects.
It does not exhaust other expression directories, optional chaining, arbitrary
object operations, or the full hardened profile.
Cases marked `noStrict`, `raw`, `module` or `async` remain in the manifest
and are classified as outside the strict, synchronous Script probe.

Raw and gross debit, whole fuel, dispatched opcodes and output-record count
come directly from the armed native delivery outcome. Subjects are not given
an output capability and successful Test262 assertions stand as their own
language checks.
For a native Throw, the API omits the thrown value; a fresh bounded unarmed
run with the same harness and lockdown captures the throw rendering as
separate evidence. Runtime-negative rows with matching rendered names are
labeled accordingly. Unexpected positive throws also get a fresh unlocked
diagnostic, which may help distinguish inherited frozen writes from
other failures. These diagnostics do not supply armed receipts.

## Reproduction

Run from a checkout containing both engine pins and `c/moddable`, with
Rust 1.91.1 and the offline Cargo cache already populated.
Supply a local Git checkout containing the exact Test262 corpus pin.

```sh
packet=rust/engine/targets/native/evidence/strict-computed-keys
"$packet/run.sh" . /path/to/test262 /path/to/output
```

Each run builds in its own disposable source/target tree and reads Test262
Git blobs directly. It records both binary digests and per-case source blob
IDs, flags, includes, classification, diagnostics and receipts.
`compare.py` requires the same cases and compares every reported field.
The [build and run logs](build-and-runs.tar.gz) record the independent builds and
verification of the harness environment.

## Paired results

The complete roster has 300 files. The two native engines agree on every recorded case field.
Comparison includes all raw, whole and gross receipts and dispatch counts for the
241 subjects that reached a native completion. Four more subjects entered delivery
and stopped at the unsupported eval operation.

| Case classification | Old | New |
| --- | ---: | ---: |
| Positive subject returned normally | 230 | 230 |
| Positive subject unexpectedly threw | 11 | 11 |
| Subject ran and stopped at unsupported eval | 4 | 4 |
| Expected parse-stage SyntaxError | 16 | 16 |
| Excluded by strict synchrony and Script selection | 39 | 39 |
| Setup, harness, relink, or admission failure | 0 | 0 |

The 39 excluded variants are 38 `noStrict` and one `async`.
The four unsupported subjects reached `eval:no-compiler` during native execution
and returned the operational unsupported outcome without a completion receipt.
The per-case category is `native-unsupported-after-dispatch`.
Of 11 unexpected throws, nine return on the unlocked diagnostic run.
Six of those nine expect writable or configurable Reflect intrinsics.
The other three assign directly to `Array.prototype.reduce` or try to delete
`JSON.stringify` or `RegExp.length`.
The remaining two also throw in the unlocked diagnostic.
`assignment/fn-name-lhs-cover.js` fails the expected empty name for an anonymous
function assigned through the parenthesized left-hand side `(fn)`.
`property-accessors/S11.2.1_A4_T8.js` reports absent `Math.random`, which the
VM already omits independently of native lockdown (`interp/realm.rs:266`).
Treat these as baseline limitations in this probe, with the exact error text in the TSV.

Both revisions pass the `target-member-computed-reference` assignment group,
including null/undefined base checks and ordering relative to object-key coercion.
Both pass the four object-key member-accessor cases `S11.2.1_A3_T1/T2/T4/T5`
and `computed-property-name-topropertykey-before-value-evaluation.js`.
The assignment case ending in `target-member-computed-reference.js` reports
21,648,864 raw and gross units, 330 whole fuel, and 312 dispatches on both.
These are language and receipt observations. They provide no count of how often
the readiness shortcut fired inside this Test262 group.

The native delivery cap was 250,000 dispatches and 1,000,000,000 whole fuel per
case. No subject hit either cap and no output records were emitted.
You can inspect [old cases](old.tsv), [new cases](new.tsv), [summary](summary.txt)
and the header-only [change table](changes.tsv).
