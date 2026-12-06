# Fresh-process native closure acceptance

From the repository root, run:

```sh
python3 rust/engine/targets/native/fixtures/native-aot-closure/run.py /tmp/ih-c1-run
```

Give the command a new evidence directory and use the engine's pinned Rust toolchain.
The command makes locked offline Cargo builds in separate target directories and retains
both Cargo build streams, the dependency inventories, the issued artifacts and the receipts.
It checks that the loader uses consensus software math and excludes the compiler, runtime bridge
and reference oracle.
For each case, a fresh ordinary process compiles the exact source and locked boot.
The loader separately verifies the new CLI artifact and runs it in a fresh process with that boot.
The verifier's work, scratch, and catalog lookup charge are checked separately from the subject's
raw fuel and dispatches.

The two checksummed M5 archives supply the seven earlier sources, ordinary code and symbols,
and independently derived entry and capture rows.
The additional holdout was picked without using candidate verifier output.
Its outer function initializes two distinct cells to 6.
One child is constructed but never called, and a different child imports the other cell
and re-exports the reference to its own inline child.
Only that innermost call increments the imported cell.
The root returns `(7 + 1) + 6`.
The ordinary result, exact fuel, bytecode and symbol digests, and independent entry and capture rows
were recorded in `holdout.json`.
The archived metadata walk applied to the holdout independently produced those rows and its
dispatch count.
The source and expectations were frozen in commit `2ae92879e`.
The recorded symbol digest in that commit omitted two hexadecimal digits.
The corrected digest comes from the original ordinary compiler output and matches the
independent fresh build.

Mutations independently change an uncalled body's end, lexical parent, capture source and frame
sequence, an imported capture descriptor, and a call's argument count.
Each mutated artifact is presented with its own matching artifact digest, and the verifier must
refuse the shape before catalog lookup or guest execution.
Exact work and scratch limits and each one-below limit are tested with a fresh verifier invocation.
The frozen legacy literal artifact is admitted through its original CLI.
