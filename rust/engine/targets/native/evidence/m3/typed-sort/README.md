# Default TypedArray sort work in a recoverable delivery

At engine commit `6eaf1a028`, two inputs of the same length produced identical
fuel receipts even when one required eight times as many comparisons.
The measurements use the native M3 MemoryStore and resident SQLite delivery adapters.
The [measurement contract](../../../../../spec/registries/native-typed-sort-work.md)
was committed before the trials.

| Uint32 elements | Ascending comparisons / shifts | Descending comparisons / shifts | Whole delivery fuel, sort / toSorted |
| ---: | ---: | ---: | ---: |
| 8 | 7 / 0 | 28 / 28 | 91 / 94 |
| 16 | 15 / 0 | 120 / 120 | 93 / 96 |

The insertion loop performed every listed comparison and shift between polls.
It added zero raw fuel and dispatched zero guest instructions with the default
comparator.
Scratch prepayment charged 16,384 raw units per element before insertion.
At length 16 the whole delivery used 6,150,136 raw units for `sort` and
6,299,464 for `toSorted`.
The latter copied 64 bytes before sorting and preserved the original receiver.

The driver checked lengths 0, 1, 8 and 16, a guest comparator, receiver and
buffer identity, and full source and result values after publication and reopen.
All 44 cases produced the same receipts and outcomes with the observers enabled
and disabled.
Each build published its own seed because the catalog identity includes source
digests.
Eight private replays repeated the same native work and retained the same ordered
outputs.
Two controls distinguished an actual interruption poll from a fuel check that
returned before polling.

## Recovery accounting

Independent arithmetic reproduced 132 tentative reserve extensions in the main
matrix.
Separate controls checked 32 resident baselines and 15 recoveries.
For the capacity fixture, the initial reserve was 288,774,204 logical work units.
It included twice the encoded state size of 168,855, an arena allowance of
288,435,456 and a control allowance of 1,038.
The successful staged delivery added 558,607,871 units.
At capacity 847,382,075 a failed next delivery spent the full reserve and
replayed the staged delivery once.
One unit below that capacity the first extension was refused, leaving only
the baseline to spend and zero staged deliveries to replay.
The logs also cover repeated attempts, late refusal and three failed replay checks.
Elapsed time, resident memory and physical store traffic remain unmeasured.
The observed comparison counts leave the conversion from recovery reserve to
bounded physical work open.

## Reproduce

The [evidence archive](observations.tar.xz) contains the Rust driver, source
instrumentation, execution scripts, raw logs and Python checkers.
From its extracted directory, the recorded results can be checked without Rust.

```sh
python3 -B verify.py logs/plain.log logs/combined.log
python3 -B verify_reserve.py logs/observed.log
python3 -B verify_reserve.py logs/capacity.log
python3 -B verify_reserve.py logs/mismatch.log
python3 -B check_baseline.py
python3 -B check_observations.py logs/plain.log logs/combined.log
```

Four deliberately altered log records check that the verifier detects a changed
delivery receipt, comparison count, fuel-refusal poll count or replay receipt.
To rerun the Rust experiments, use a checkout containing the recorded commit,
Rust 1.91.1 and a populated Cargo dependency cache.
Extract the archive and run the following from the repository root, setting
`packet` to the absolute path to the extracted scripts.
The scripts build a minimal Cargo workspace from the recorded Git objects.

```sh
out=$(mktemp -d /tmp/typed-m3.XXXXXX)
bash "$packet/run.sh" "$out"
bash "$packet/capacity.sh" "$out"
bash "$packet/baseline_run.sh" "$out"
```
