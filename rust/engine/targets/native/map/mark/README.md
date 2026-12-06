# Marking current entries in a durable Map

The [contract](../../../../spec/registries/native-map-clean-mark.md) fixes two
histories and the expected identities in each.
An ordinary resident VM runs its existing exact collector.
An observation build of M4R1 stops after marking in the reference memory and
SQLite stores. The observer records each newly marked slot and the current Map
rows visited when a marked owner is expanded.
The fixture determines the labeled identities independently from stored globals,
weak references and the rows committed at each setup step.

From the repository root, use the [native build prerequisites](../../README.md),
the pinned Moddable submodule, the four generated XS bundles and an offline Cargo cache.
Choose a new output directory.

```sh
out=$(mktemp -d)
here=rust/engine/targets/native/map/mark
bash "$here/run.sh" "$out/trial"
cat "$out/trial/summary.txt"
```

The runner exports the recorded engine revision and applies the observation patch
in the disposable copy. Its Cargo log identifies the Rust test and the libraries
linked with it. Each build constructs its own histories because the native schedule
fingerprint includes VM source.

The raw log includes the complete observed mark sets.
The checker projects those sets onto the ten named targets and their ten weak
wrappers. It verifies each visited row and edge against the committed identities.
Five deliberately changed traversals exercise the checker. A separate store
failure interrupts an ordered read, and a fresh attachment repeats the intact case.

The SQLite counts cover requests at the adapter boundary. The independent closed
database inspections used to label the graph run outside those counts.
These small fixtures test reachability and publication boundaries. Scaling,
reclamation, and the production collection transaction have separate requirements.
