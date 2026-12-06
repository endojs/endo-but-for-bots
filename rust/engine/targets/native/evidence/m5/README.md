# Compiler-free literal trial

The frozen [admission packet](../../fixtures/native-aot-trial/independent/README.md)
predates the first loader.
The first executable passed all 81 cases.
The [recorded run](literal.zip) preserves its digest and results alongside the later
locked builds and independent replay at `4842458f0`.
Recreate the builds with the [pilot commands](../../README.md#m5-strict-literal-pilot).
The archive contains the observations and logs, with no executables.
Use a new run directory when verifying a different revision.

The producer compiles strict UTF-16 source and accepts the specified four-instruction
shape only.
The consensus loader executes the verified signed-byte literal in the VM.
Its Cargo build excludes the compiler, runtime bridge and reference oracle.
The two binaries passed source, context, grant, artifact and malformed-input controls.
Verification examined 216 input bytes across passes and counted 228 logical work units.
The 64-bit build accounts for 512 bytes of explicit buffers.
All three focused budget tests passed, including fresh verification at exact limits.
This measures neither process memory nor compiler-generated stack overhead.

No published format or consumer behavior changes in this pilot.
Broader instruction transfer rules, guest compartment authorization, cached loading
and the combined restart fixture remain open.

## Native delivery baseline for guest compartments

At revision `cef144aab`, the native delivery entry point refused a guest that attempted
to create a child Compartment, evaluate a closure there and read the child's home global.
The prior committed state survived on the M3 memory and M4R1 SQLite paths.
The VM's constructor explicitly refuses this operation during metered native delivery.
The existing literal artifact runner executes in a fresh interpreter.
An integrated child delivery therefore still needs a verified entry installed in a
specific guest environment and a snapshot representation for its identity and lifetime.

The [control fixture](native_delivery_baseline.rs) used two closures sharing a counter,
an independent counter and a pending await in the same guest environment.
Across uninterrupted execution, publication and cold store reopen within the same process,
fulfillment emitted 1, 11, 13, 2 and 21 in order, with a raw receipt of 19,649,872.
Rejection emitted 1, 12, 13, 2 and 22, with a raw receipt of 20,043,088.
Both preserved the closure and promise aliases.
This establishes a restart baseline for those guest values.
Cross-compartment calls and compiler-free native delivery remain open.

To reproduce, copy the control fixture into `rust/endo/tests/native_delivery_baseline.rs`
in a disposable checkout at the indicated revision, then run from its root:

```sh
RUST_MIN_STACK=33554432 cargo test --offline --locked -p endo \
  --features native-delivery --test native_delivery_baseline -- --nocapture
```

## Closures in portable code

At `b1cf002be`, the ordinary compiler and locked native interpreter ran three
strict Scripts that capture a mutable lexical cell.
Two calls to the same closure returned 809 and 2021 for different initial values.
Two closures sharing one cell returned 1314, observing both mutations in order.
The first two programs each emitted 73 code bytes with three nested entries.
The sibling closures emitted 120 bytes with four entries.

The stock artifact producer refused to package all three compiled programs.
A fourth program, a symbol-free arrow returning 7, isolated the loader's six-byte
literal-body restriction. The captured programs reached its empty-symbol check first.
Only the literal control produced an artifact that the separate loader executed.
The [capture packet](captures.tar.xz) preserves the sources, bytecode, entry ranges,
exact ordinary VM receipts, producer and loader observations, and reproduction commands.

The next trial can use these cases to check a bounded validator that follows inline
function entries, tracks lexical cells and verifies that sibling captures share a cell.
Executing the resulting artifact in a fresh compiler-free loader is the first check.
Restoring both callable entries and their shared cell from a checkpoint is a later check.

## Executing captured code without the compiler

At `e8242a1f0`, a separate native VM executable ran the archived code and symbol
atoms and two additional ordinary closures. An offline producer supplied the same
trusted lockdown program. The VM binary's locked Cargo build contained neither
the compiler nor the runtime package. The original five results, fuel receipts
and dispatch counts matched the archive. A program with two distinct cells starting
at 4 returned 5566 in 70 dispatches (4,971,656 raw fuel). A symbol-free arrow
evaluating `17 * 3 + 2` returned 53 in 18 dispatches (1,461,792 raw fuel).

The [execution and metadata packet](closure-execution.tar.xz) contains both executables'
sources, commands, dependency lists, bytecode and results at `b1cf002be` and
`e8242a1f0`. A separate bytecode walk derives expected metadata for 18 entry
ranges and reproduces the seven dispatch totals. Only the existing literal packet
has verified artifact admission. The observed raw-byte execution establishes a runtime
baseline for the [portable closure trial](../../../../spec/registries/native-aot-closure-trial.md).

## Verified numeric closures

At `eed3ec872`, a fresh compiler-free consensus VM admitted the ordinary compiler's
eight trusted-root Scripts under trial profile 2.
The loader matched the ordinary VM on result, raw subject fuel and dispatch count
for every case, including the exact entry and capture tables frozen before integration.
The holdout exercised a nested function updating its grandparent's cell through its parent.
It returned 14, consumed 4,944,096 raw fuel and dispatched 67 instructions.
Its admission used 1,541 logical verifier work units and 964 bytes of accounted scratch.
Each case passed at its measured limits and refused with either limit one unit lower.
The original literal admission still passed all 81 independent vectors.

The [acceptance runner](../../fixtures/native-aot-closure/README.md) reproduces the two
builds, compares the boot and subject bytes and writes the per-program observations.
The loader build uses the VM and software math and runs without the source compiler.
The next gate retains guest closures across a checkpoint and compares their behavior
after fresh-process reopen to uninterrupted execution.
