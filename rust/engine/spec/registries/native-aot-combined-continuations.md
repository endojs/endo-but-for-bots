---
id: native-aot-combined-continuations
kind: registry
target: rust
depends: [native-aot-suspended-admission]
affects: [IH-AOT-VERIFY-1, IH-AOT-RESTORE-1, IH-RSM-FRAME-1]
---

# Combined profile continuations

Profile 5 admits the strict Script and nested entry layout from the ordinary compiler.
This section records the continuation extension for the `mapped.child` frozen in
`targets/native/fixtures/native-aot-trial/combined-inputs.json`.
It was derived by compiling the UTF-16 code units with
`compile_atoms_units_with_meter(source, Goal::Script, true, ParseMeter::new())`
and recursively decoding each inline body with the ordinary opcode length rules.
The emitted Script has 1,042 code bytes and 195 symbol bytes.
The offsets below describe this input and are not verifier constants.

| Instruction offset | Ordinary bytecode or region | Successors or effect |
| --- | --- | --- |
| 312 | begin_strict 0; reserve 8; retrieve 3 | Import gate, shared and pause |
| 318 | start_async | Run the new activation with no operands or handlers |
| 319 | new_temporary × 3; integer 0; set_local 5; pop | Slots 4, 5, 6 are private temporaries |
| 327 | catch_2 +202 | Install catch target 532, saving zero operands and six slots |
| 332 | await | Pop gate and suspend with cursor 333 |
| 333 | branch_status +4 | Fulfill to 339; reject to 532 by restoring the catch cuts |
| 335 | set_result; branch_2 +341 | Compiler return-status arm, unavailable to plain await |
| 471 | new_local; integer 0; let_local 7; pop | Enter the loop scope |
| 479 | refresh_local 7 | Refresh initialized loop slot before entering loop head at 481 |
| 487 | branch_else +31 | Consume condition and exit to 520 or enter the body |
| 518 | branch −39 | Join back at 481 with identical operands and scope |
| 520 | unwind 1 | Leave the loop scope |
| 524 | set_result; branch_2 +152 | Store return value and enter the return cleanup at 680 |
| 528 | branch_2 +155; uncatch | Compiler normal try tail, bypassed by unconditional return |
| 532 | catch_2 +157 | Install cleanup target 692 with the same saved cuts |
| 535 | new_local; exception; let_local 7; pop | Enter the disjoint catch binding scope |
| 675 | throw | Restore the cleanup cuts and transfer to 692 with the thrown value |
| 676 | unwind 1; branch +6 | Compiler normal catch tail, bypassed by unconditional throw |
| 680 | integer 1; pull_local 5; branch +5 | Mark return and transfer to the shared uncatch |
| 686 | integer 2; set_local 5; pop | Compiler normal completion arm |
| 691 | uncatch | Pop the current handler |
| 692 | exception; set_local 4; pop | Save the exception value and clear the exception register |
| 742 | await | Pop pause and suspend with cursor 743 |
| 743 | branch_status +2 | Fulfill to 747; reject out of the async function |
| 745 | set_result; end | Compiler return-status arm, unavailable to plain await |
| 792 | get_local 5; branch_if +3 | Test the pending completion selector |
| 796 | get_local 4; throw | Propagate the pending throw |
| 799 | integer 1; get_local 5; strict_equal; branch_else +0; end | Complete the return |

The continuation verifier admits a structured subset.
It derives each successor from its signed immediate, checks exact boundaries and verifies
operand and lexical shapes at joins, including the loop back edge and each handler cut.
The loop has one mutable local, whose declaration is outside the back edge and whose
scope is unwound on the exit edge.
The catch binding has a separate declaration and cannot be reached with the loop binding live.
A protected instruction can throw into its current handler, which restores the saved state,
pops the handler, and supplies an exception.
A normal transfer from the try to finally uses the verified return epilogue and drops the
active handler exactly once.
The handler rows delimit protected clauses using the same convention as profile 4.
The first ends at the structural `UNCATCH` before the catch target, and the second
ends at the shared `UNCATCH` before the exception target.
The verified try-return edge retains the first handler until the shared `UNCATCH`.
Its compiler epilogue cannot throw before removing that live handler.
The compiler's bypassed scaffolding is checked structurally and does not add a reachable
normal completion.
Async rejection dispatch and unreachable return-status arms have distinct edges.
The verifier accepts two awaits with no private operands beneath the awaited value.
Neither the straight-line bodies nor an await may write the private completion slots
outside the verified prologue and cleanup sequences.

A suspend record uses the wire layout in `native-aot-trial-packet.md`.
The gate row for this input is `(332, 333, 0 operands, 6 locals, 1 handler, mask 1)`.
The pause row is `(742, 743, 0 operands, 6 locals, 0 handlers, mask 6)`.
At both sites the imported cells precede the three private temporaries.
Within the saved locals, the exception and completion selector are respectively the
third-last and second-last slots.
The gate selector is zero.
At the pause selector one preserves the pending result register, and zero preserves the
pending exception value in the exception slot.
