---
id: native-aot-suspended-admission
kind: registry
target: rust
depends: [native-aot-suspended-baseline, native-aot-trial-packet]
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-RESTORE-1, IH-RSM-FRAME-1, IH-RSM-FUEL-1]
---

# Admit the combined strict Scripts and bind their suspended activations

Use disposable profile 5, envelope version 1, strict Script goal 1, mapped context 1 and
trusted root context 2 for the complete [combined packet](native-code-restart-vectors.md).
The source digest includes the profile and context.
Use one checked verification budget for all requested artifacts at open.
For mapped entries, validate the exact trusted source binding and preassigned child grant
before linking in the target environment.
Drive the root Scripts with the same native meter and bounded delivery operation as A3.

Use the [ordinary value rules](native-aot-combined-values.md) and
[continuation rules](native-aot-combined-continuations.md).
Derive the entry, capture, handler and suspension tables from the ordinary bytecode and
compare the complete supplied tables on acceptance.
For each verified suspension, the descriptor names the owning entry, instruction and
resume successor, pending completion mask, and saved operand, local and handler counts.
Before resuming a restored activation, resolve the actual callable and its defining child,
match the relocated segment to the artifact, and match the saved cursor to a verified
suspension in that entry.
Check the live saved operand and local categories, the handler targets and cuts, the
pending-completion slots, and the Promise reaction that resumes the activation.
Qualify these across both suspension points and both completion branches in the frozen history.

The ordinary reference may run with an inherited compiler.
The compiler-free run requires profile-5 admission of each executed Script and fresh native
store opens at the first await and at the await inside finally.
Report admission, ordinary execution and verified restart as separate observations while
any of those gates remains open.
