# Native rooted closure restart

The [ordinary SQLite control](../../fixtures/native-aot-closure-restart/ordinary.md)
fixes the reference behavior of two strict Scripts before portable admission.
The seed calls the same factory twice with 7 and stores the resulting sibling functions
and one alias in ordinary guest objects.
The invocation calls the alias, reads both cells, mutates the other activation,
changes a global and calls the detached readers again.

| Execution | Raw fuel | Whole fuel | Dispatched instructions |
| --- | ---: | ---: | ---: |
| Verified seed | 8,621,808 | 131 | 119 |
| Ordinary invocation | 18,994,072 | 289 | 272 |
| Verified invocation in uninterrupted process | 18,994,072 | 289 | 272 |
| Verified invocation after SQLite reopen in a fresh process | 18,994,072 | 289 | 272 |

Both successful histories committed tag 7 with bytes `[1, 1, 1, 1]`, followed by tag 7
with bytes `[47, 47, 8, 48, 47, 8, 51, 51]`.
The cold consumer first attempted the invocation with 288 whole fuel.
It exhausted its budget, discarded the provisional VM, reopened the same seed frontier,
and completed with 289.
A subsequent read-only process observed the second committed frontier and its ordered
effects without dispatching the guest.

The offline producer packaged the ordinary compiler's exact 215-byte seed and 366-byte
invocation and issued a source binding for each.
The separate consumer build selected consensus software math and native view hardening.
It received bytecode and trusted catalog data and ran without the compiler or runtime bridge.
The seed verifier used 4,784 logical work units and 4,108 accounted scratch bytes.
The invocation verifier used 22,385 logical work units and 5,272 accounted scratch bytes.
These costs are separate from the subject fuel in the table.

The restore compares the retained segment against read-only relocation using the restored
name table, then checks the concrete function entries, environments and capture references.
The local SQLite transaction holds the binding alongside the state and output.
The fixture separately checks its ordinary guest roots and aliases.
At the seed frontier it checked one 215-byte segment, five guest functions and four
capture edges against a restored positional table containing 477 names.
The successor contained 483 names.
Checking an incorrect sibling entry, interchanged activation cells or a different root
alias against the same predecessor refused the binding.
Ordinary reopen still succeeded.
This trial covers one standalone guest environment and one retained code segment.
Child compartments, suspended frames and a general portable history format remain open.

Run the compiler-free comparison from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-closure-restart/run.py
```

The [native integration tests](../../../../ironhorse-runtime/tests/rooted_artifact.rs) also compare
the accepted entry and capture tables with an independent reading of both ordinary programs.
