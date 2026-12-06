---
id: native-aot-root-driver-handlers
kind: registry
target: rust
depends: [native-aot-trial-packet]
affects: [IH-AOT-VERIFY-1]
---

# Native root driver exception transfer

Profile 4 uses the trial packet's existing entry, capture and handler layouts.
The entry's handler index is the first index of its group, including an empty group's insertion
index.
Decode instructions with the pinned ordinary unlinked XS encodings.
The bounded forward-only control grammar admits the paired catch and cleanup scaffold in the five
native child-delivery root drivers.
It admits one scaffold at a time in an entry, ordinary conditional and unconditional control inside
its clauses, and independent scaffolds in inline entries.

An admitted scaffold begins with three temporary slots for exception, selector and result, and the
selector initialized to integer zero.
Its first `CATCH_1` or `CATCH_2` saves an empty operand stack and the live lexical prefix.
No branch may enter the initialization sequence after its first instruction.
All target displacements are signed little-endian and measured from the following instruction.
The additional ordinary forward branch form is `BRANCH_2`.
The try clause exits with a forward unconditional branch to the common normal epilogue.
A structural `UNCATCH` immediately after this branch has no incoming execution edge.
The first catch target immediately follows that delimiter.
It begins with a second `CATCH_1` or `CATCH_2` saving the same cuts for catch-body throws.
A throw consumes the innermost handler and restores its cuts before landing.
For Script clauses the compiler resets the result at clause entry.
The catch clause declares a new named local, consumes the pending exception with `EXCEPTION`,
initializes that exact local with `LET_LOCAL_1`, and unwinds it before normal convergence.
The catch local name must differ from those in the saved prefix, including captured names, because
normal catch-scope removal must preserve the prefix's name mapping.
The rest of the lexical prefix retains its declaration and initialization state.
Ordinary edges stay within their clause and join on identical live operand and binding categories and
result state.
The sole cross-clause normal branch joins the completed catch clause at the normal epilogue with
equal live state after trimming the catch local.
Its incoming paths retain either the first or second handler, respectively.

The common epilogue sets the selector to integer two, pops it, then pops the active handler with
`UNCATCH`.
The second exception target immediately follows that `UNCATCH`.
It reads and clears the exception and stores it in the exception temporary.
The normal fall-through also executes this transfer before branching on its nonzero selector.
A `BRANCH_IF_1` tests the selector and skips exactly the reload and `THROW` of the exception
temporary.
Only the normal path reaches that successor.
No admitted operation in a protected clause may write the selector or otherwise disturb the saved
lexical prefix.
Any temporary scope opened after the saved cut must be closed on normal completion.
The cleanup has no guest finally body and its throw escapes the current entry.

Emit a kind-0 row from the first catch fall-through to its structural delimiter and a kind-1 row
from the second catch fall-through to the common `UNCATCH`.
Each row names its independently verified target and saved operand and lexical depths.
The common normal suffix is fixed and cannot throw before removing the live handler.
Handler rows are grouped by owner entry and increasing protected-range start.
No suspend rows are produced.
The limits on packet sizes, metadata counts, instructions, edges, slots, work and working storage
remain the trial limits.
The bounded control grammar additionally limits each entry to one active scaffold and at most 127
unresolved ordinary forward edges.
