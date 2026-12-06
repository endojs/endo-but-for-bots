# Native computed property access

At `56b88a88c`, a non-index string property key can use the same prepared intrinsic
names as the TypedArray iterator path.
IronHorse checks the current environment after key coercion and interning.
When names and globals are already current, it can return before checking the full proof.
Other calls that lack a valid proof still perform the ordered installation.

## Time inside a native delivery

The [release probe](warm.rs) creates a fresh standalone VM, locks it down, and compiles
and links the script before starting the timer.
It measures an entire guest loop, checks the resulting sum, and records raw fuel, gross
fuel, and dispatches. Each pair of release binaries used Rust 1.91.1, consensus Math
and native view hardening. The order of the two executables alternates by sample.
The table gives medians of 12 timed samples per build after one warm-up per workload.

| Guest workload | Iterations per delivery | `29a8e179f` | `56b88a88c` |
| --- | ---: | ---: | ---: |
| Static read with settled names | 30,000 | 5.511 ms | 5.529 ms |
| Computed read with settled names | 30,000 | 8.280 ms | 7.982 ms |
| Parse a fresh name then do a static read | 256 | 0.428 ms | 0.441 ms |
| Parse a fresh name then do a computed read | 256 | 8.338 ms | 0.449 ms |

The final workload makes a new ordinary name pending before each read.
The static controls include the same loop and, in the final pair, the same JSON parsing.
Raw fuel, gross fuel and dispatch count agreed for each workload across all processes.
These local elapsed times exclude cold attachment, relink, publication and replay.
Use the [individual samples](warm.tsv) alongside logical work counts for comparisons
on another machine. Concurrent builds can affect these measurements.

```sh
packet=rust/engine/targets/native/evidence/m3/computed-key-install
out=$(mktemp -d)
python3 -B "$packet/warm.py" build 29a8e179f "$out/before"
python3 -B "$packet/warm.py" build 56b88a88c "$out/after"
python3 -B "$packet/warm.py" compare "$out/before" "$out/after"
```

## Publication and restart

The [native consumer fixture](../../../../../../endo/tests/ironhorse_computed_key_readiness.rs)
uses a persisted object, changes its property from 7 to 23 with a non-idempotent write,
and checks the result after rollback, private replay, publication and reopen.
It also checks that key coercion precedes the getter and setter, that one-short fuel stops
at the recorded debit, and that the persisted name floor and new names retain their order.
The ten baseline cases passed unchanged on both memory and SQLite.
The [instrumented comparison](paired.md) separately checks the installer visits, accepted
historical layouts and the two deliberately altered implementations.
The [native locked property corpus](../../strict-computed-keys/README.md) adds a
300-file Test262 comparison under D2.

At `d319452f9`, the [native gate archive](native-gates.tar.xz) records and verifies
122 M3 delivery checks, 140 M4 checks and three hardening-pilot checks.
It contains the full per-case logs and build fingerprints.
The same engine passed 405 consensus VM library tests with one ignored.
The 59-file strict constructor comparison preserved all D1 and D2 receipts,
including the 13 previously classified throws.
