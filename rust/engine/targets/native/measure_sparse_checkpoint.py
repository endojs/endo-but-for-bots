"""Measure the sparse-edit vector for IH-NATIVE-CHECKPOINT-1 and IH-RECOVERY-HEAP-1.

Run from the repository root with Python 3 and an existing release worker.
Use --worker for another build. Each trial starts with a fresh database and
each wake starts a fresh process. The operating-system page cache stays warm.
Timings cover the worker protocol and first file publication, without app
journal or metadata work. WAL size is sampled before the writer closes.
"""

import argparse
from contextlib import closing, contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import sqlite3
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

PROFILE = "sparse-checkpoint-benchmark"
LIMITS = {
    "crankBudget": "100000000",
    "bootstrapBudget": "1000000000",
    "slotCeiling": 2_000_000,
    "chunkCeiling": 512 * 1024**2,
}
SAMPLES = 5
FIELDS = ("boot_ms", "publication_ms", "wake_ms", "first_delivery_ms",
          "checkpoint_ms", "wal_bytes", "staged_boot_bytes")
EDIT = "a[a.length - 1]++;"
TAIL = "a.length, a[0], a[1], a[a.length >> 1], a[a.length - 2], a[a.length - 1]"


def expect(actual, expected):
    if actual != expected:
        raise ValueError(f"expected {expected!r}, got {actual!r}")


def receive(proc, op):
    line = proc.stdout.readline()
    if not line:
        raise RuntimeError(f"worker closed stdout before {op}")
    response = json.loads(line)
    if response["op"] != op:
        raise RuntimeError(f"expected {op}, got {response}")
    return response


@contextmanager
def worker(binary, directory, heap, mode):
    command = [binary, heap, PROFILE, directory / "lease",
               json.dumps(dict(LIMITS, heapMode=mode)), directory / "boot.js"]
    start = perf_counter()
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as proc:
        try:
            ready = receive(proc, "ready")
            yield proc, ready, (perf_counter() - start) * 1000
            proc.stdin.close()
            if proc.wait() != 0:
                raise RuntimeError(f"worker exited with status {proc.returncode}")
        finally:
            if proc.poll() is None:
                proc.kill()


def request(proc, op, **fields):
    start = perf_counter()
    proc.stdin.write(json.dumps(dict(op=op, **fields)) + "\n")
    proc.stdin.flush()
    result = receive(proc, "result")
    return result, (perf_counter() - start) * 1000


def publish(binary, directory):
    private = directory / "private"
    heap = directory / "heap"
    with worker(binary, directory, private, "create") as (proc, ready, boot):
        staged = sum(path.stat().st_size for path in directory.glob("private*"))
        start = perf_counter()
        commit, _ = request(proc, "checkpoint", token=ready["nextToken"], close=True)
    expect(commit["token"], ready["nextToken"])
    publish_closed(private, heap)
    return heap, commit["token"], boot, (perf_counter() - start) * 1000, staged


def publish_closed(private, heap):
    directory = private.parent
    for suffix in ("-wal", "-journal", "-shm"):
        try:
            private.with_name(private.name + suffix).lstat()
        except FileNotFoundError:
            continue
        raise ValueError(f"unexpected sidecar after close: {suffix}")
    with private.open("rb") as image:
        os.fsync(image.fileno())
    private.rename(heap)
    fd = os.open(directory, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def observe_writes(heap):
    # These persistent triggers live only on the isolated observer database.
    # SQLite fires the UPDATE trigger even when an upsert submits identical bytes.
    with closing(sqlite3.connect(heap)) as db, db:
        db.execute("CREATE TABLE observed_chunks (op TEXT, bytes INTEGER)")
        for op, row in (("INSERT", "new"), ("UPDATE", "new"), ("DELETE", "old")):
            db.execute(f"""
                CREATE TRIGGER observe_{op} AFTER {op} ON chunk_exts BEGIN
                    INSERT INTO observed_chunks VALUES ('{op}', length({row}.bytes));
                END
            """)


def trial(binary, size, boot, observe=False):
    with TemporaryDirectory() as scratch:
        directory = Path(scratch)
        (directory / "boot.js").write_bytes(boot)
        heap, token, boot_ms, publication_ms, staged = publish(binary, directory)
        if observe:
            observe_writes(heap)
        with worker(binary, directory, heap, "resume") as (proc, ready, wake_ms):
            expect(ready["token"], token)
            delivery, delivery_ms = request(proc, "deliver", source=EDIT)
            expected = [size, 3, 0, 0, 0, 5]
            expect(json.loads(delivery["result"]), expected)
            commit, checkpoint_ms = request(
                proc, "checkpoint", token=ready["nextToken"], close=False
            )
            expect(commit["token"], ready["nextToken"])
            wal_bytes = heap.with_name("heap-wal").stat().st_size
        with worker(binary, directory, heap, "resume") as (proc, ready, _):
            expect(ready["token"], commit["token"])
            restored, _ = request(proc, "deliver", source="void 0;")
            expect(json.loads(restored["result"]), expected)
        if observe:
            with closing(sqlite3.connect(heap)) as db:
                (manifest,) = db.execute("SELECT value FROM meta WHERE key = 'manifest'").fetchone()
                # The store manifest starts with version, schema and the IHB1 signature.
                expect(manifest[18:22], b"IHB1")
                # Persisted small-section 5 is METR, with a length-prefixed version and digest.
                (meter,) = db.execute("SELECT bytes FROM small_sections WHERE id = 5").fetchone()
                version_end = 28 + int.from_bytes(meter[24:28], "big")
                expect(len(meter), version_end + 32)
                return {
                    "boot_fingerprint": manifest[22:54].hex(),
                    "meter_version": meter[28:version_end].decode(),
                    "meter_digest": meter[version_end:].hex(),
                    "logical_chunk_writes": {
                        op.lower(): {"rows": rows, "bytes": payload_bytes}
                        for op, rows, payload_bytes in db.execute(
                            "SELECT op, count(*), sum(bytes) FROM observed_chunks GROUP BY op"
                        )
                    },
                }
        return (boot_ms, publication_ms, wake_ms, delivery_ms, checkpoint_ms, wal_bytes, staged)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", type=Path,
                        default=Path("target/release/thixotrope-ironhorse-worker"))
    binary = parser.parse_args().worker.resolve(strict=True)
    print(json.dumps({
        "worker_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "platform": platform.platform(),
        "profile": PROFILE,
        "worker_features": "native consensus, deliver-v1",
        "limits": LIMITS,
        "trials": SAMPLES,
    }), flush=True)
    for mib in (16, 64, 100):
        size = mib * 1024**2
        boot = (
            f"globalThis.a = new Uint8Array({size}); a[0] = 3; a[a.length - 1] = 4; "
            f"globalThis.thixotropeTakeOutbound = () => [{TAIL}];"
        ).encode()
        trials = [trial(binary, size, boot) for _ in range(SAMPLES)]
        medians = {
            field: round(median(samples), 2)
            for field, samples in zip(FIELDS, zip(*trials))
        }
        print(json.dumps({
            "mib": mib,
            "boot_sha256": hashlib.sha256(boot).hexdigest(),
            **medians,
            **trial(binary, size, boot, observe=True),
        }), flush=True)


if __name__ == "__main__":
    main()
