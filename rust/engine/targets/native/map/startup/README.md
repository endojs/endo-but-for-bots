# Reproduce logical wake attribution

Use this directory at the commit that recorded the observation.
The [contract](../../../../spec/registries/native-wake-observer.md) freezes the event
format and acceptance checks.
The [original output](missing.json) lacks the scopes needed for attribution.
An independent author froze [the checker](check.py) before the observer ran.
Its self-test constructs two different phase assignments with identical original totals.

Use Python 3.11 or later, the native gate's [build prerequisites](../../README.md)
and an offline Cargo cache.
Run at the repository root.

```sh
here=rust/engine/targets/native/map/startup
python3 -B "$here/check.py" --self-test
python3 -B -m unittest discover -s "$here" -p 'test_*.py'
out=$(mktemp -d)
python3 -B "$here/run.py" run "$out/pair"
python3 -B "$here/run.py" verify "$out/pair"
```

The runner exports the pinned source from Git and builds the original release test.
It saves a copy of that executable before applying [the observer patch](observer.patch)
to the disposable export.
The second build uses the same Cargo options and its own new seed databases.
The VM source fingerprint changes in the observed build.
Do not exchange databases between the two builds.
Each child owns its writer through close.
The parent hashes the closed database and any WAL and rollback journal before each
observed child, including the published edit used for the alias probe.
The transient shared-memory index is outside this digest.

Both sets of rows must pass the original matrix check.
Compare all fields across builds except the three elapsed times.
Reconcile each acquisition in the instrumented stream with the original counters
over the interval they actually cover.
Only the observed run supplies phase attribution.
The recorder reports the event vector's allocated capacity in bytes.
It excludes serialization buffers, the process allocator and other scratch.
Statement counters cover the original instrumented calls.
Store write events can denote attempts, including work before a statement completes.
Physical I/O, WAL growth, native allocations and deferred work remain open.

## Recheck retained evidence

Extract the archive in the [evidence directory](../../evidence/m4/README.md) to an empty
directory and run the following from the same revision.

```sh
out=$(mktemp -d)
tar -xf rust/engine/targets/native/evidence/m4/startup.tar.xz -C "$out"
python3 -B "$here/run.py" audit-archive "$out"
```

This checks retained build metadata, packet, source identifiers, logs and derived
summary. The archive omits binaries and the disposable build tree.
Only local verification also compares the executable bytes and build environment.
