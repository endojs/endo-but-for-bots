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
