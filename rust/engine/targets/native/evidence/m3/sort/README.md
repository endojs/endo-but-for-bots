# Native sort work before repricing

The [diagnostic packet](../../../../../spec/registries/native-sort-work.md) specified
the input shape, comparison counts and expected flat charge before the run.
A separate author derived the [rank and volume checks](verify.py) from that packet.
All 12 clean and observed cases agreed on the receipt and the readback marker.
At each count, increasing the string length from one to 4,096 UTF-16 units multiplied
the decoded volume by 4,096 without changing either charge.

| Method | Count | Comparisons | Slots moved | Units decoded at length 4,096 | Native raw | Delivery raw |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| sort | 64 | 272 | 448 | 2,228,224 | 2,113,536 | 3,245,624 |
| toSorted | 64 | 272 | 448 | 2,228,224 | 1,081,856 | 2,213,944 |
| sort | 256 | 1,472 | 2,304 | 12,058,624 | 8,454,144 | 9,586,232 |
| toSorted | 256 | 1,472 | 2,304 | 12,058,624 | 4,276,736 | 5,408,824 |

The [probe](probe.rs) publishes the seed in a fresh memory store, resumes it and
calls one method once.
It publishes again before checking the entire ordering, receiver and result identities
and the original alternating order for `toSorted` in a separate delivery.
The [instrumented build](observer.patch) records active net debit at native entry
and exit and counts decoded vector lengths, rank pairs and merge moves.
The shared prefixes make logical comparison volume calculable from the rank trace.
This count does not measure machine instructions, allocator costs or elapsed time.
The observer changes the source fingerprint and each build uses independent histories.

## Recheck

The [archive](baseline.tar.gz) retains raw outputs, Cargo logs, input and executable
hashes and toolchain details.
The verifier checks both output streams and exercises 20 negative controls.
Its flat-charge assertion characterizes the original gap.
A future schedule needs separate acceptance checks.

```sh
here=$PWD/rust/engine/targets/native/evidence/m3/sort
out=$(mktemp -d)
tar -xzf "$here/baseline.tar.gz" -C "$out"
python3 -B "$here/verify.py" --self-test
python3 -B "$here/verify.py" "$out/clean.log" "$out/observed.log"
```

## Reproduce

Use the [native delivery prerequisites](../../../README.md) and run at the repo root.
The wake runner prepares the same disposable source revision, submodule and bundles.

```sh
export RUST_MIN_STACK=33554432
export PYTHONPATH=$PWD/rust/engine/targets/native/map/startup
python3 -B -c 'from pathlib import Path; import run, sys; run.prepare(Path(sys.argv[1]))' "$out/src"
cp "$here/probe.rs" "$out/src/rust/endo/tests/native_sort_probe.rs"
(
  cd "$out/src"
  for mode in clean observed; do
    if [ "$mode" = observed ]; then
      git apply --whitespace=error "$here/observer.patch"
    fi
    cargo +1.91.1 test --locked --offline --release -p endo --features native-delivery \
      --test native_sort_probe -- --exact native_sort_probe --nocapture \
      >"$out/$mode.rerun" 2>&1 || exit 1
  done
)
python3 -B "$here/verify.py" "$out/clean.rerun" "$out/observed.rerun"
```

The original run used Cargo's JSON output and invoked a saved copy of each release
binary with the same test arguments.
A candidate must still preserve the original profile, check before expensive work,
and demonstrate coercion order, abrupt completions, supplied comparators, rollback
and exact versus one-short fuel.
