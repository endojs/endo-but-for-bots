# Native baseline on upstream llm

Run on December 6, 2026 with IronHorse `372e6adc087e4ca66700caa6380001a5b6cffc73`,
engine tree `6be7110418f9b246fae52cf82db151b702b4f473`, on arm64 macOS.
The [trial drivers][trials] come from the pushed `codex/pigiron` revision
`43958514e62f8bb16cd5cbc5ce27d8340d445b54`.
The engine uses meter 10, snapshot format 26, VM rows 6 and SQLite schema 38.
The language comparison uses platform Math.
The paired SQLite driver uses consensus Math.
Several workloads ran concurrently, so wall times illustrate this run under load.
Use the counters and guest observations to establish the gaps.
Repeat on an idle machine before setting performance limits.

[trials]: https://github.com/endojs/endo-but-for-bots/tree/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/engine-trials

## Evidence by requirement

| Requirement | Observation at the unmodified revision | Remaining work |
| --- | --- | --- |
| IH-U8H-SEM-1 | The native exotic-object control passed. Both 1 MiB direct fixtures survived publication. | Verify ordinary descriptors, symbols, cycles, accessors, repeated hardening and aliases at all sizes. |
| IH-U8H-WORK-1 | [Both 100 MiB runs](paired/README.md) exhausted the heap after 988,263 computrons. The two calls in `property/integrity.rs` materialize keys via `property.rs`. | Measure both passes, indexed reads, scratch and fuel separately from allocation and publication. |
| IH-U8H-RESUME-1 | The inherited SQLite case passed. Both failed large deliveries left the seed intact. | Compare a successfully hardened, reopened view with uninterrupted execution and one-short replay. |
| Successful prefix | The [paired rollback trial](paired/README.md) rewound to 7 and needed both A and B replayed to reach 42. | Retain A when B exhausts its budget, then publish the ordered effects and state together. |
| Selective wake | A million-object Map hit loaded the entire collection section. The indexed trial still decoded unrelated objects. | Isolate selected bodies, bound attachment and confirm a hit, miss and edit through close. |
| Collection and restart | The inherited async, iterator and full collection controls passed. The indexed trial traced a million entries at explicit GC. | Qualify the combined representation and independent cleanup input. Check iteration against the standard as well as the resident VM. |

## Inherited native controls

Use Rust 1.91.1, locked manifests and Moddable `23b4d6b0a65f35209d9118c4c13c6c9b3e68784d`.
From the repository root the commands below passed 10 async, 18 iterator, 2 full collection
and 76 SQLite lifecycle cases.
The [test log](native-tests.txt) records the case names and verdicts.
The [closure benchmark](closures.txt) completed the full matrix, including 100,000 instances.
The [native workflow](../README.md) also selected the exact inherited typed-array case
and repeated one of the 76 SQLite cases.
Its result cannot close an independent witness gap.

```sh
export RUST_MIN_STACK=33554432
cargo test --manifest-path rust/engine/Cargo.toml --locked -p ironhorse-snapshot \
  --test iterator_carry --test async_carry --test full_collection
cargo test --locked -p ironhorse-store-sqlite --test engine_lifecycle
CARGO_INCREMENTAL=0 cargo test --manifest-path rust/engine/Cargo.toml --locked \
  --release -p ironhorse-262 --test hardened_closures_bench \
  -- --ignored --nocapture --test-threads=1
```

## Map controls

The [unpatched run](unpatched-map.txt) came first.
For both number and object keys, the 1,000,000-key hit returned 500000.
The object-key hit loaded 40,000,017 collection bytes and 80,024,800 slot bytes during
attachment, including 2,000,791 instance records counted after the initial slot read.
The guest operation alone charged 27 computrons.
A single point lookup remains expensive outside the guest meter.

The [paired experiment](map-medians.txt) used a disposable copy of the patched binary
with its stock and indexed modes interleaved.
All 175 pairs agreed on the result, raw meter and whole computrons.
For the million-object hit, medians over five fresh processes were 514.646 ms in stock mode
and 9.083 ms indexed, summed from open through close for each sample.
The indexed hit read one indexed row and one 5,120-byte slot page during execution.
That page held 64 keys and 64 values.
The experimental layout therefore fails the zero-unrelated-body requirement.
The indexed database also used 183,238,656 bytes, up from 126,009,344 bytes.
An explicit exact collection traced 1,000,000 entries.
The two induced publication failures preserved the previous head.

See the [seed](map-seed.txt.gz), [samples](map-samples.txt.gz),
[layout](map-layout.txt.gz) and [restart, fault and GC witnesses](map-witnesses.txt.gz).
Reproduce with Rust 1.88.0, the driver's standalone lock and a disposable output directory.
The Map fixture allows 16 million slots and 512 MiB of chunks.
Use the byte pilot's smaller limits for hardening.

```sh
base=372e6adc087e4ca66700caa6380001a5b6cffc73
evidence=43958514e62f8bb16cd5cbc5ce27d8340d445b54
scratch=$(mktemp -d)
patch="$PWD/rust/engine/targets/native/evidence/unpatched-driver.patch"
git archive "$evidence" rust/engine-trials/ironhorse-map | tar -x -C "$scratch"
trial="$scratch/rust/engine-trials/ironhorse-map"
mkdir "$scratch/stock"
git archive "$base" rust/engine rust/endo/ironhorse-store-sqlite | tar -x -C "$scratch/stock"
(
  set -e
  cd "$scratch/stock/rust/endo/ironhorse-store-sqlite"
  mkdir -p examples
  cp "$trial/Cargo.lock" .
  cp "$trial/map_trial.rs" examples/
  (cd examples && git apply --unidiff-zero "$patch")
  cargo +1.88.0 build --release --offline --locked -j 2 --example map_trial
  for key in number object; do
    for n in 1024 1000000; do
      for op in seed get miss; do
        python3 "$trial/process.py" 180 target/release/examples/map_trial \
          "$op" "$scratch/$key-$n.sqlite" "$n" "$key" 0
      done
    done
  done
)
sed "s/^revision=.*/revision=$base/" "$trial/run.sh" > "$trial/refresh.sh"
bash "$trial/refresh.sh" "$PWD" "$scratch/paired"
```

The [stock driver adaptation](unpatched-driver.patch) removes experimental methods
and forwards commits without inspecting the consuming admission token.
Only the scratch driver changes.
Write counters unavailable in that arm remain unreported.
The paired experiment uses the original driver with the revision substitution above.
