# Which metadata rules limited mapped Test262 admission

The strict compiler produced code for all 302 pinned weak built-in subjects.
At `541abc303d96f09ea3c7446183e76305d7b62ae9`, the first reported barrier in
87 of the 217 combined-profile refusals was the bytecode for a literal `false`.
Another 28 first encountered `typeof`.
For 67 subjects, the combined analyzer encountered a local-variable initialization
whose abstract binding state differed from the one that profile accepts.
[Per-subject sites](first-sites.tsv) and [original admission results](../strict-weak-mapped-admission/README.md).

| First observed barrier | Combined subjects | Rooted subjects |
| --- | ---: | ---: |
| False literal opcode | 87 | 61 |
| Local binding state at `VAR_LOCAL_1` | 67 | 0 |
| `typeof` opcode | 28 | 28 |
| Constructor function opcode | 0 | 122 |
| Other profile rules | 35 | 67 |
| All refused | 217 | 278 |

Each count identifies the first stopping point on the stock compiler's output.
Supporting one instruction may expose a later unsupported instruction or binding shape
in the same subject. Executed programs and assertions have a
[separate ledger](../strict-weak-mapped-execution/README.md).

The diagnostic records the original source line of the failed check and the last
instruction the analyzer decoded. The opcode column identifies the instruction at a width
refusal. Elsewhere it provides context for a state, operand or control-flow check.
Both profiles reproduced every uninstrumented artifact digest and refusal category.
Each refused attempt produced exactly one site record, and none of the accepted attempts
produced one. Two passes over all 604 subject/profile pairs yielded identical ledgers.
The source archive, validated Test262 blobs and existing profile rules determine the run.
The added diagnostics only observe metadata derivation.

Run from the repository root with a Rust 1.91.1 offline Cargo cache and the same Test262
export as the original admission sweep.

```sh
packet=rust/engine/targets/native/evidence/strict-weak-mapped-sites
bash "$packet/run.sh" . /path/to/test262 /path/to/new-output
```
