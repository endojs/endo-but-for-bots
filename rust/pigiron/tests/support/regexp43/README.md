# Frozen native RegExp profile 43 checkpoints

The producers link to profile 43 at `ddfd72d296d90d986d01214cc46ba3665e3a1cf6`.
The patch only appends fixture-writing tests to that revision.
Each producer leaves the parked fixture untouched and uses a second database to observe
the original execution cuts in fresh processes.

The base fixture contains a live RegExp with an aliased receiver and an object-valued
lastIndex, a saved exec identity, and a dormant function that returns a fresh literal.
The old executable uses 451 credits to match and publish tag 43 payload `[1,2]`.
The 450-credit cut preserves the parked checkpoint.
Verification takes 102 credits and publishes tag 43 payload `[43]`.
The consumer fixture parks an async job with a retained resolver.
The old executable aborts at 1,957 credits and uses 1,958 credits to resume and publish
tag 43 payload `[42,1,2,43]`.

From the repository root, regenerate from the pinned revision into a temporary directory
with the Cargo cache populated.

```sh
repo_root=$(pwd)
fixture_dir=$(mktemp -d)
mkdir "$fixture_dir/source" "$fixture_dir/out"
git archive ddfd72d296d90d986d01214cc46ba3665e3a1cf6 \
  Cargo.toml Cargo.lock rust-toolchain.toml rust | tar -xf - -C "$fixture_dir/source"
(
  cd "$fixture_dir/source"
  git apply "$repo_root/rust/pigiron/tests/support/regexp43/produce-v43.patch"
  CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 \
    PIGIRON_VERIFIED_PREDECESSOR_OUT="$fixture_dir/out" \
    cargo test --locked --offline -p pigiron --all-features \
      --test regexp_checkpoint --test regexp43_consumer_transfer write_genuine_43
)
shasum -a 256 "$fixture_dir"/out/v43-*
```

| Parked fixture | SHA-256 |
| --- | --- |
| `v43-base.sqlite` | `faf5058aaceaf1f087c78817f933d2dec6d5c86b35d85d4e9d6700826bf1cafc` |
| `v43-consumer.sqlite` | `cd4967a4dca442be5c054c9b6ce86b8e04f3763099ee15b7b98965448273f9ed` |
| `v43-consumer.json` | `2520c0ed11d0bf4fea9bb1c86255962b8eb9b3f84c108979cc2b82831afb6d96` |

The reader tests compare complete logical points against the matching warm branch
and pin the resulting point digests observed on the two producer replay databases.
