# Native assignment-pattern restart witnesses

The profile 42 sources exercise an assignment target selected before a yield or await.
The async cases suspend with two open iterators and distinguish their close order.
The native test checks the same source bytes before and after a fresh-process restart.

The profile 41 writer links to the independently archived native library from the
async-generator release at `ecc613d3c`. Its library SHA-256 is
`628446b9ac49c9739ee3131bdcb41c2a53b8e96a2ca57b8ba329aa42ddd413e4`.
The seed takes 200 credits. Releasing the Promise takes 247 credits and publishes
the ordered bytes `[41, 0]` and `[9, 1]`. From this directory, set `frozen_deps` to
the directory containing that library and use the matching Rust 1.91.1 toolchain.

```sh
fixture_dir=$(mktemp -d)
rustc --edition=2021 -L "dependency=$frozen_deps" \
  --extern "pigiron=$frozen_deps/libpigiron.rlib" write-v41.rs -o "$fixture_dir/write-v41"
"$fixture_dir/write-v41" "$fixture_dir"
shasum -a 256 "$fixture_dir/v41-parked.sqlite"
```

## Profile 42 checkpoint read by profile 43

The frozen `v42-parked.sqlite` was written by `write-v42.rs` linked to the
unchanged profile 42 library at `c1405af53940786efd63ac5e4b316113eeadc9a0`.
The seed uses 512 credits and parks an async generator inside a destructuring
assignment after selecting its receiver and opening two iterators.
The installed resolution source exhausts its budget at 297 credits and settles
at 298 credits under `pigiron-script-work-42`.
The installed verification source uses 59 credits and publishes one record with
ordinal 0, tag 42, and payload `[42]` after checking the receiver, setter,
iterator close order, and fulfillment.
The profile 43 build tests each step in a separate native process.

From the repository root with Rust 1.91.1, regenerate the fixture and the two
original profile 42 outcomes in a temporary directory.

```sh
fixture_dir=$(mktemp -d)
mkdir "$fixture_dir/source" "$fixture_dir/target"
git archive c1405af53940786efd63ac5e4b316113eeadc9a0 rust/pigiron rust-toolchain.toml \
  | tar -xf - -C "$fixture_dir/source"
(
  cd "$fixture_dir/source"
  CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build \
    --manifest-path rust/pigiron/Cargo.toml --target-dir "$fixture_dir/target" \
    --features native-sqlite
)
profile42_lib="$fixture_dir/target/debug"
rustc +1.91.1 --edition=2021 -L "dependency=$profile42_lib/deps" \
  --extern "pigiron=$profile42_lib/libpigiron.rlib" \
  rust/pigiron/tests/support/assignment-patterns/write-v42.rs -o "$fixture_dir/write-v42"
"$fixture_dir/write-v42" "$fixture_dir"
shasum -a 256 "$fixture_dir/v42-parked.sqlite"
cargo test -p pigiron --features native-sqlite --test regexp43_predecessor
```

The frozen SQLite SHA-256 is
`9a888bce26ad7991ae8ee2f47b2c4ac7ef6fd98a46a576ea5c5b6b38801b5dac`.
The test also pins the sorted logical-record digests from the predecessor's
parked, settled, and verified databases.
