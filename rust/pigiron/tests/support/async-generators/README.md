# Frozen profile 40 SQLite checkpoint

The [fixture writer](write-v40.rs) was linked against the archived profile-40
native library from qualification revision `2acb0db5c7bbe927f9aac75ea4098f0cd34f1fa7`
with library SHA-256 `6f0124439d26ce30482adeb41c9e60464498f3da4cde624f33328cd3c4d54942`.
It checks the code header, checkpoint format and work schedule independently.
The [seed](v40-seed.js) parks at an async iterator step.
Settlement emits `[40]`, then closes the iterator and emits `[1]`.

| Observation | Native result |
| --- | --- |
| Seed fuel | 154 |
| Settlement fuel | 148 |
| Parked database SHA-256 | `6b55c33a67450ff90fc8116f07800fd1f12334af11f13b06ec511ae9d2a4fc5f` |
| Parked point SHA-256 | `434a1de9e6df30f75b5e41880b74aa549aa0df0cb0655edf53613e780a96bb09` |
| Settled point SHA-256 | `ebcba0b93a63090b55ea13f66ad8c530ba520d9ba1de1f58a1935c760f9bd41d` |

From this directory, set `frozen_deps` to the archived dependency directory
that contains the library with the recorded digest.
Use the matching Rust toolchain and an empty temporary directory.

```sh
shasum -a 256 "$frozen_deps/libpigiron.rlib"
fixture_dir=$(mktemp -d)
rustc --edition=2021 -L "dependency=$frozen_deps" \
  --extern "pigiron=$frozen_deps/libpigiron.rlib" write-v40.rs \
  -o "$fixture_dir/write-v40"
"$fixture_dir/write-v40" "$fixture_dir"
shasum -a 256 "$fixture_dir/v40-parked.sqlite"
```

The logical point digest processes space and key order.
Each entry contributes a one-byte space and its key and value, each prefixed
by a big-endian u64 byte length.
