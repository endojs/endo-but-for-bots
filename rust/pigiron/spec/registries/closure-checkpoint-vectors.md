---
id: closure-checkpoint-vectors
kind: registry
target: rust
affects: [AOT-FORMAT-1, AOT-RESTART-1, HEAP-EXECUTION-1, TURN-DELIVERY-1, METER-BOUNDARY-1]
---

# Profile 26 closure checkpoint vectors

This qualification covers the ordinary captured-cell path of the
[wire registry hole](../holes/wire-registries.md).
Use profile 26, wire version 1, goal 1, required feature mask 67108863, logical
checkpoint format `26`, `locked-realm-bootstrap-v12`, and `pigiron-script-work-26`.
The [native errors registry](script-native-errors.md) defines that tuple.
The [artifact header](../decisions/aot-artifact.md), [Script wire](script-wire.md),
[execution and fuel registry](script-execution.md) and [heap point records](heap-point-records.md)
supply the layout, instruction semantics and fuel schedule.
The [closure record codec](../nodes/closure-record.md) covers the closure record
value independently of the VM.

## Exact inputs

The empty Script is zero source code units. The following setup source is one line
with no final line terminator.

```js
let next; { let x = 0; next = function () { x = x + 1; return x; }; }
```

The invocation Script consists of exactly `next();` with no final line terminator.
Provision all three sources in compartment 1 before publication.
The setup Script captures the mutable block cell for `x` and saves the closure in the
persistent global lexical cell `next`. The ordinary function has no formals, name binding,
arrow receiver or method home. Both invocations resolve the same `x` cell.

## Point bytes and identities

Compare the complete empty and setup artifacts to independently assembled bytes.
Write the four frames using the published constants, function rows and opcode operands.
Derive the source digest directly from the exact source, and the artifact address directly
from the independently assembled bytes.
Record all frame bytes and digests with the evidence so a reviewer can reproduce them
without the compiler or SQLite.
The [native vector](../../tests/closure_checkpoint_vectors.rs) constructs the full
artifact bytes from separate frame payloads and checks the stored code and grants.

| Script | Artifact bytes | Artifact SHA-256 |
| --- | ---: | --- |
| Empty | 126 | `235bd3d0792f017de690646b61fdb0dcc2f897b2acccdccb9affa542206dc1ad` |
| Setup | 278 | `09845d334691961dd6eeacc1bdfd8729d0a9ea6a17ffcd409c37760b08633eba` |
| Invocation | 151 | `1539c5d35b26ba3d3c81a314474258a99d3c6c5b905ba2a1aceb9b082be2b9d7` |

The trusted grant has an Execution-space key consisting of ASCII `admit:`,
compartment 1 as an eight-byte big-endian integer and the 32-byte source digest.
Its value is the 32-byte code address, which is also the entire key of the
Code-space artifact point. The Code-space point contains the full artifact bytes.

Inspect the logical Execution-space points. SQLite page bytes, physical encodings and
journal placement are outside this vector.
Derive object IDs from the fresh deterministic allocation path or bind fixture variables
to the actual IDs through the point graph, then compare the entire key and value for each
point. If binding variables, verify every linked identity through an independent key read
and preserve the raw bytes in evidence.

| Point | Exact key fields | Exact value fields |
| --- | --- | --- |
| `next` lexical cell | ASCII `script-lexical/`, compartment 1 as an eight-byte big-endian integer, ASCII `next` | `03 06`, then the closure object ID as an eight-byte big-endian integer |
| Retained closure | ASCII `script-closure/`, closure object ID as an eight-byte big-endian integer | Setup artifact SHA-256, `00 00 00 01`, compartment 1, home global ID, captured block scope ID, each ID an eight-byte big-endian integer |
| Captured cell | ASCII `script-scope/`, captured scope ID as an eight-byte big-endian integer, ASCII `x` | `03 04`, then the eight-byte big-endian binary64 bits for the current value |

The full cell value is `03 04 0000000000000000` after setup,
`03 04 3ff0000000000000` after the first successful call and
`03 04 4000000000000000` after the second.
The closure record and its home and scope references do not change.
The setup's only nested function has artifact-local index 1.
The home global ID must equal the value of the compartment 1 Root-space
`script-global/` point. The scope and home global refer to distinct ordinary heap objects, each with
the one-byte Heap header `01`. The retained ordinary constructor has header `0e`.
Each header key consists of tag `01` followed by the corresponding eight-byte ID.

## Warm and cold replay

The instruction charges come from the [Script schedule](script-execution.md#meter-and-quotas).
The two return routing debits come from
[protected completion metering](script-exceptions.md#metering).
Read the following trace in program order, including the outer Script instructions that
resume after the nested function returns.
An invocation has zero arguments, zero formals, an ordinary parameter scope with an
implicit arguments cell, a captured scope containing `x` and an empty body scope slot.
Each reference to `x` visits the parameter scope and then the captured scope.
The empty body scope is skipped by name resolution and still discarded on return.

| Event | Added credits | Cumulative |
| --- | ---: | ---: |
| Script InstantiateBody, Undefined, Load next, Call | 4 | 4 |
| Ordinary function entry, capture validation, parameter scope and arguments cell | 4 | 8 |
| Function InstantiateBody | 1 | 9 |
| Load x and two scope visits | 3 | 12 |
| Number 1 and numeric addition | 2 | 14 |
| Store x and two scope visits | 3 | 17 |
| Function SetCompletion | 1 | 18 |
| Load x and two scope visits | 3 | 21 |
| ReturnFunction, select the terminal sink, discard the body scope slot | 3 | 24 |
| Script SetCompletion | 1 | 25 |
| Script ReturnScript | 1 | 26 |

At 25 credits the final Script ReturnScript debit fails after assignment has staged
the modified cell. At 26 credits the call completes with zero remaining.
The fixture uses ordinary Script delivery with an empty Promise queue. It does not
charge the consumer resolver extension's separate artifact-load schedule.

Publish setup to SQLite. Perform two calls at the independently derived exact
budget on a warm control, publishing each call with a unique revision.
For the cold branch, close the setup store and reopen it from the committed head
without installing or compiling inputs. Each exact call on the cold branch runs in
a fresh native process. The regression exercises the public delivery API, which
observes quiescence and fuel while keeping JavaScript completion values inside the VM.
Attempt the first call with one credit less.
Require fuel exhaustion, no sealed input, no new persisted head, and exactly the setup
cell bytes in both the group and a fresh store snapshot.
Retry at the exact budget from the same group and commit. Close and reopen again
for the second exact call. Require the warm and reopened stores to agree on quiescence,
schedule, each call's consumption and remaining balance of zero, committed frontier
increments and all listed point bytes, including the cell values 1 and 2.
