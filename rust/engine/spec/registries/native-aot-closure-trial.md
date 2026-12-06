---
id: native-aot-closure-trial
kind: registry
target: rust
depends: [native-verified-artifact, native-compartment-restart]
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-AUTHORITY-1, IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FUEL-1]
---

# Verifying portable closures from the ordinary compiler

Use the [disposable artifact packet](native-aot-trial-packet.md) with a trusted
root strict Script and a separately built compiler-free loader. The existing
[capture evidence](../../targets/native/evidence/m5/README.md#closures-in-portable-code)
pins ordinary engine behavior and the earlier artifact refusals. This trial extends the
producer and loader for a straight-line numeric closure family. Other standard
JavaScript features remain part of the broader engine roadmap.

Use envelope version 1, trial profile 2, strict Script goal 1, and trusted root
context 2 for this gate.
Use the exact source digest and table encodings defined by the disposable packet,
including profile 2 in the digest.
Only entry zero can be submitted by the consumer.
Nested entries are entered by ordinary guest calls.
The existing profile 1 loader and its frozen vectors keep their original meaning.
These numbers identify local experiments.

## Construction and call

Carry the ordinary compiler's unlinked code and canonical symbol atom into the
packet. Decode every instruction and operand in the root and all nested bodies.
Derive entry intervals from inline function definitions. A parent resumes immediately
after its child's code. Only a checked call enters the child. Require strict entry,
proper nesting, complete body ownership, valid symbol and lexical indices, and
appropriate termination. Compare independently reconstructed entry and capture rows
to the declared rows before passing a verified handle to execution.

Track the operand stack, scope slots and temporary function environment through every
admitted opcode. Publish the supported opcode widths, operand roles, input states,
output states and bounds as part of this trial. Derive declarations in lexical order.
`RESERVE_1` describes reserved capacity; actual declarations and imported captures
determine the live scope. Bytecode scope indices are one-based and separate from
symbol operands. In metadata, number the capture sources of each kind from zero. Count
owned declarations as locals and imported cells separately. Include CALL markers and
the temporary capture environment in maximum operand depth. Relocate the complete segment, including nested symbol operands,
against the target environment after verification.

A mutable declaration creates a distinct cell per parent activation. At child
construction, derive each capture's source from the visible parent slot and the
`STORE_1` operations. At child entry, verify `RETRIEVE_1` against those imported
references. Two siblings capturing one parent cell must observe each other's writes.
Distinct declarations and distinct activations remain independent even when their
values or names agree. Use the ordinary VM's function construction and cell references.

Check callable construction, CALL and RUN frame markers, operand counts, numeric
operations, result register and return discipline as a sequence. Derive maxima for
operands, scope and nested calls within the packet's bounds. Debit validation work
for decoded instructions, transfers and metadata comparisons. A trial cap or
unsupported operation refuses before VM execution. Keep verifier charges and subject
execution fuel independently observable. Record trusted catalog lookup charges separately
from subject execution in the ordinary/loader comparison.
For this trial report a catalog lookup allowance of 16 + 16 times the number
of requested UTF-16 code units, using the packet's lookup price.
It measures a single lookup separately from verification, boot, and subject dispatch.
Bound the predicted dispatch count of each entry at one million, counting repeated
calls to the same child each time they execute.
These caps bound the native experiment and do not select a release execution profile.

## First execution gate

Compare ordinary execution and verified loader execution in fresh processes with
the same locked root, catalog and boot state. Assert exact results, raw fuel and
dispatches. Collect separate evidence for each binary's build and dependencies.
The following values come from the ordinary compiler and raw compiler-free VM controls in the [execution
packet](../../targets/native/evidence/m5/README.md#executing-captured-code-without-the-compiler).

| Script | Result | Raw subject fuel | Dispatches | Code bytes / entries |
| --- | ---: | ---: | ---: | ---: |
| Literal | 7 | 476,440 | 4 | 6 / 1 |
| Symbol-free arrow | 7 | 1,199,640 | 14 | 21 / 2 |
| Same closure twice, initial cell 7 | 809 | 3,857,008 | 53 | 73 / 3 |
| Same closure twice, initial cell 19 | 2021 | 3,857,008 | 53 | 73 / 3 |
| Sibling mutator and reader | 1314 | 6,186,712 | 87 | 120 / 4 |
| Two equal-valued but distinct captured cells | 5566 | 4,971,656 | 70 | 92 / 3 |
| Symbol-free arrow with arithmetic | 53 | 1,461,792 | 18 | 27 / 2 |
| Nested call importing a grandparent cell through its parent | 14 | 4,944,096 | 67 | 126 / 5 |

The last row uses the independently frozen
[ordinary source and expected metadata](../../targets/native/fixtures/native-aot-closure/holdout.json).
It checks that an unused sibling captures the first of two equal-valued variables
and that the called grandchild updates the second through its parent's imported cell.

Freeze independent expected entry/capture tables with the ordinary compiler corpus.
Add separately authored sources with two distinct equal-valued captures, reordered or
renamed bindings, and another no-capture arithmetic expression. Keep an unseen
structurally different supported program for review after the rules are frozen.
Vary a nested entry length, its lexical parent, a capture source and a call operand
individually, including in an uncalled function. Check refusal and absence of guest
execution. Re-run the existing literal packet and exact verifier work/space controls.

## Restart gate

The five execution controls finish with Numbers. Use a separate rooted program for
restart. Retain two sibling closures, an alias and a second activation of the same
factory. Publish at quiescence; compare a later verified invocation on an uninterrupted
VM with a fresh-process reopen. Check callable identity, sharing within an activation,
independence across activations, home environment, ordered effects and exact fuel.
An under-budget delivery must leave the predecessor reusable.

The existing snapshot rows can represent code segments, function ranges, environment
references and heap cells. Check whether they suffice for this trial before changing
the store. Compiler-free restart must also bind the admitted artifact and entry to
the restored program and use the same trusted boot and catalog. Verify any retained
linked representation against its artifact and restored symbol map. Exercise a missing
artifact, mismatched entry and capture layout. Child compartments and suspended async
frames join the combined restart witness after the same-environment gate passes.

The [restart criteria](native-aot-closure-restart.md) specify how to reconstruct linked
code, check retained entry and capture bindings, and compare the rooted guest histories.
