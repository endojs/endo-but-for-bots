# M3 storage trial

The MemoryStore control first failed compilation because the trial store module and entry
points did not exist.
The same control then passed through the reference backend.
The SQLite library fault suite passed three cases, including a child entry point invoked by the
crash test in two separate processes.

```sh
cargo test --manifest-path rust/engine/Cargo.toml -p ironhorse-snapshot --test native_publication
cargo test -p ironhorse-store-sqlite --lib publication::tests
```

| Boundary | Independent observation |
| --- | --- |
| Transaction writes completed, commit still possible | A separate read-only SQLite connection saw the seed heap rows, frontier, transaction data and empty pending list. The attempt remained unresolved. |
| Writer killed before commit | After waiting for the writer to exit, the same durable tuple reopened with guest scalar 7. The settled attempt reconciled as absent. |
| Writer killed after commit, before acknowledgement | A new read snapshot and a new connection saw the same committed tuple. The guest scalar reopened at 42, frontier 2, with ordered tagged bytes 41 and 42 and distinct occurrence identities. |
| Precommit error returned | SQLite completed rollback. The seed tuple remained authoritative. |
| Postcommit error returned | SQLite reported an uncertain result. Durable proof confirmed the request and the reopened heap held 42. |
| Disposition before and after commit | Rollback retained both pending batches. After loss of the successful disposition's acknowledgement, the new snapshot retained only the second batch, the disposition proof and the unchanged frontier and heap. |
| Torn-write sensitivity | Deleting the batch outside the committed transaction produced the committed heap and frontier with missing output. The independent expected-tuple comparison detected the change. |
| Zero-output publication | MemoryStore retained the last publication proof, advanced the frontier, and did not append a batch. The earlier batch survived until its own disposition. |
| Frontier and heap crank count | Both backends refused an inconsistent candidate without changing the durable seed. SQLite also refused recovery of a manifest with the correct heap token and a forged crank count. |

The trial SQLite database uses the fixture application ID `M3T1`, WAL and full synchronous
commits.
Its heap and section tables use the existing heap schema.
The SQL `meta` table holds a fixture-tagged state row and a separate row per pending batch,
ordered by the zero-padded hexadecimal publication revision in the key.
Each publication runs through the existing verified heap write in one immediate transaction
with the metadata and optional new batch.
Disposition uses the same writer transaction class and atomically records consumer data, a
disposition proof and removal of the selected batch.
Readers use a single SQLite read transaction to pair the manifest, metadata and pending rows.

The trial head combines the heap commit token with a monotonic revision that changes on both
publication and disposition.
The trial writer requires the checkpoint crank count to equal the resulting input frontier under
the same commit isolation.
The last proof binds the submitted marker, expected head, profile, input count and identity
digest, ordered effects and consumer data to the durable successor.
Its lifetime is separate from the pending rows.
Each pending row retains its originating proof.
An effect is identified by the originating heap commit token and its ordinal within that batch.
These identifiers and encodings are trial fixtures.

The SQLite library's legacy coverage and trial controls passed 22 tests.
The legacy writer-exclusion integration test passed.
The snapshot integration command passed the publication control and all 26 checkpoint tests.
The checkpoint and collection token-pairing test passed separately.

```sh
cargo test -p ironhorse-store-sqlite --lib --test writer_exclusion
cargo test --manifest-path rust/engine/Cargo.toml -p ironhorse-snapshot --test native_publication --test store_checkpoint
cargo test --manifest-path rust/engine/Cargo.toml -p ironhorse-snapshot --lib checkpoints_and_collections_pair_on_the_commit_token
cargo test -p ironhorse-store-sqlite --lib publication::tests::publication_crash_before_and_after_commit -- --exact
```
