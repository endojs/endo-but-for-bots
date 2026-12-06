# Restoring an empty evaluator table

The native emitter uses a snapshot envelope that can contain both host functions and
guest evaluator recipes.
On standalone snapshots in this fixture the emitter survives restart and the evaluator
table is empty.
Revision `a250705b2` built and hardened a temporary shared reference machine every
time it entered the evaluator restore function, including when it had no recipe to look up.
At `f588cc8bf` the same 24 empty tables restored with zero reference machines built there.
The separate validation of shared primordial roots has its own reference machine.

The [paired observation](observed.tsv) includes the four memory and SQLite cases
with one or 64 historical chunk extents each.
It counts the initial attachment, funded delivery, abort followed by an exact-fuel
retry, private replay after a failed successor, and post-publication reopen.
Each case kept the same raw and gross receipt of 4,557,905, 60 dispatches, output
bytes `[7, 11, 1]`, and reopened read `[1, 11]`.
The original integration test also checks the published frontier and the rollback.
The nonempty control exercised restored evaluators, bound functions and accessors.
The malformed-context suite included an invalid evaluator kind.
The two suites continued to build one recipe reference machine per nonempty table.
These observations count constructions and guest-visible outcomes.
The fixture does not isolate time, host allocations, or shared-root validation work.

## Reproduction

Use the native build prerequisites and an offline Cargo cache.
The [runner](run.sh) exports each revision into a disposable source tree.
Its Rust observer counts table entries and calls to the recipe-reference constructor.
Each run creates fresh stores. The same optional Cargo target directory can serve both.

```sh
packet=rust/engine/targets/native/evidence/m3/evaluator-restore
out=$(mktemp -d)
CARGO_TARGET_DIR="$out/build" "$packet/run.sh" a250705b2 "$out/before"
CARGO_TARGET_DIR="$out/build" "$packet/run.sh" f588cc8bf "$out/after"
python3 -B "$packet/compare.py" "$out/before" "$out/after" > "$out/observed.tsv"
diff -u "$packet/observed.tsv" "$out/observed.tsv"
```

The [original paired logs](paired-logs.tar.xz) include both exact commit hashes.
After extracting the archive, run the comparison with its `eval-before` and
`eval-after` directories.

The [native gate archive](native-gates.tar.xz) contains the verified 116 delivery,
129 Map and reclamation, and three hardening verdicts at `f588cc8bf`.
The release reference-Map rerun reproduced the earlier 16 logical observations at
1,024 and 1,000,000 entries.
The strict constructor suite reproduced the original completion and both raw receipts
on each of the 59 pinned Test262 subjects, including the 13 classified throws.
