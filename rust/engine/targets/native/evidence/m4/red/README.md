# M4 numeric wake red at M3

Source archive is 6a52af6b3eabdc8e51311f0e5b973202fbeea69e. The engines and
SQLite adapter are unchanged. Only the standalone examples in this archive
differ from that Git tree. No repository files were edited for this run.

The full-toolchain M3 Endo adapter has a 1,000,000-slot boot admission limit.
The one-million reference-value fixture occupies 2,003,075 slots. This driver
uses the existing strict Script compiler, native VM delivery with lockdown
and private byte effects, snapshot publication store session, checked atomic
SQLite publication, and reconciliation. It uses a scratch-only ceiling of
16,000,000 slots and 512 MiB chunks for both seed and probe. With the normal
restore ceiling, the first probe eagerly reads the full collection and slot
inventory and then fails with Admission(HeapExhausted). See
default-cap-control.txt.gz.

## Results

Every hit and miss produced the intended output and the checked durable
outbox contained it after commit. The one-byte miss cannot be mistaken for
a four-byte positive marker. Fresh processes at both scales independently
reopened committed closed seeds. The Python driver chooses one hit from a
fixed PRNG and records expected markers in an independent sidecar table.
The guest marker sequence is a separate full-period 32-bit recurrence.

| N | Cases | COLL bytes in attach | Slot rows | Slot bytes | Instance records in rows after first |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,024 | Four hits, two misses, one arithmetic-only | 40,977 | 21 | 102,460 | 1,559 |
| 1,000,000 | Same cases | 40,000,017 | 7,825 | 40,061,500 | 1,000,535 |

The M3 adapter's eager image restore gives the negative result before guest
execution and publication. The record counter measures all instance records
in returned slot rows after the first row. It is an aggregate witness, while
the eager decoder and the fixture establish that unrelated marker bodies were
restored. The counter does not enumerate SQLite pager, WAL, close-time,
caches, or all publication work. This run covers numeric point red and one
quiet red, with no lost-ack fault, pin, identity-key, write, GC, or acceptance
claim. See wake.txt.gz. Timing under concurrent work is diagnostic only.

## Reproduce

Create an empty directory outside the checkout on macOS.
Set `src` to the checkout root, then run the following commands there.
The `.txt` suffix keeps the archived source separate from the live test inventory.
The process helper paths in these runner copies are relative to the extracted tree.

```sh
red="$src/rust/engine/targets/native/evidence/m4/red"
git -C "$src" archive 6a52af6b3eabdc8e51311f0e5b973202fbeea69e rust/engine rust/endo/ironhorse-store-sqlite | tar -xf -
pkg=rust/endo/ironhorse-store-sqlite
mkdir -p "$pkg/examples"
gzip -dc "$red/Cargo.lock.gz" > "$pkg/Cargo.lock"
cp "$red/wake_red.rs.txt" "$pkg/examples/wake_red.rs"
cp "$red/map_trial.rs.txt" "$pkg/examples/map_trial.rs"
cp "$red/"*.py .
cp "$red/run_stock.sh.txt" run_stock.sh
export CARGO_TARGET_DIR="$PWD/target" RUST_MIN_STACK=33554432
cargo +1.91.1 build --manifest-path "$pkg/Cargo.toml" --locked --release \
  --features ironhorse-vm/consensus --example wake_red
python3 run_wake.py
cp -c wake-1000000.sqlite default-cap-reproduction.sqlite
# Expect Admission(HeapExhausted) in this control.
M4_KEEP_DEFAULT_CAP=1 python3 process.py 180 target/release/examples/wake_red \
  probe default-cap-reproduction.sqlite 1000000 0 1373319656
cargo +1.91.1 build --manifest-path "$pkg/Cargo.toml" --locked --release --example map_trial
bash run_stock.sh
```

The stock comparison shares the M3 Git pin and runs the adapted M0 driver's ordinary
lazy-resume and checkpoint API with platform Math.
See `stock.txt.gz`.
The [M0 evidence](../../README.md#map-controls) also retains the earlier paired trial.
