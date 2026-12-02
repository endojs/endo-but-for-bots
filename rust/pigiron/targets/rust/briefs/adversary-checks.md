Run `mutate <unit>` and inspect the comparison, assignment and boolean mutants.
Use semantic edits for plausible faults outside those operators.
Write any killing checks in the integration-test form specified in the check-writer
addendum, in your private evidence directory. For a code-adversary review, run your
independent boundary probes against an isolated copy of the Cargo unit.
For direct Cargo diagnostics set `CARGO_TARGET_DIR` to your private scratch directory
outside `gen/`.
The porter will place accepted tests in separate `check/adv-<topic>.rs` files.
