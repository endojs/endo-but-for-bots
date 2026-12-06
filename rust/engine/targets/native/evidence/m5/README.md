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
