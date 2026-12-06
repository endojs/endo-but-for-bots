# Historical M4T1 SQLite fixtures

Both files were produced with Rust 1.91.1 at Endo revision
`c3475cbfc9c656295c4b435eaec533dd2cc6f82f`, whose store schema is v38.
The [generator](generate.rs) writes a one-row Map with the ordinary v38 writer, closes it,
and converts a copy through the v38 M4T1 conversion entry point.
The generator then reopens the converted copy and checks its indexed row count.

| File | SHA-256 |
| --- | --- |
| `ordinary.sqlite` | `ee681a45defb1963155b33d7e2c557e1b98b8a3ca7018bff105e554425839fd8` |
| `converted.sqlite` | `6713f1cb1e91f952d3ba602aad6812f71b60e40c4d46fce7b94e15a007c86784` |

The current binary checks both historical admission refusals without modifying the files.
The current-schema conversion refusal is covered by
[`indexed_publication.rs`](../../indexed_publication.rs).
The original format and session controls run at the pinned v38 revision.

To regenerate equivalent fixtures from the repository root, use a disposable archive.

```sh
revision=c3475cbfc9c656295c4b435eaec533dd2cc6f82f
scratch=$(mktemp -d)
git archive "$revision" Cargo.toml Cargo.lock rust-toolchain.toml rust | tar -x -C "$scratch"
cp rust/endo/ironhorse-store-sqlite/tests/fixtures/m4t1-v38/generate.rs \
  "$scratch/rust/endo/ironhorse-store-sqlite/examples/m4t1_v38_fixture.rs"
(
  cd "$scratch" &&
  cargo run --locked -p ironhorse-store-sqlite --features ironhorse-vm/consensus \
    --example m4t1_v38_fixture -- "$scratch/m4t1-v38"
)
```

The writer and converter draw fresh pairing tokens, so regenerated files have different digests.
