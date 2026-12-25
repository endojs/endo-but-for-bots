"""Check IH-RECOVERY-WAKE-1 with the test-only SQLite VFS worker.

Run from the repository root after building the sqlite-fault fixture:
    python3 -B rust/engine/targets/native/test_worker_reads.py --worker /path/to/probe

The JSON reports xRead calls and requested bytes for the main database and WAL
combined. The counts include SQLite metadata and any short reads. They do not
measure physical device traffic or residency in the VM.
"""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from measure_sparse_checkpoint import LIMITS, PROFILE, expect, publish, receive, request

PROBE = (
    "[scalar, a.length, a[0], a[1], a[(a.length >> 1) - 1], "
    "a[a.length >> 1], a[a.length - 2], a[a.length - 1]]"
)


@contextmanager
def traced_worker(binary, heap, mode, name):
    trace = heap.parent / f"{name}.jsonl"
    limits = dict(LIMITS)
    if mode is not None:
        limits["heapMode"] = mode
    command = [binary, heap, PROFILE, heap.parent / "lease", json.dumps(limits)]
    env = dict(os.environ, IH_SQLITE_HEAP=str(heap), IH_SQLITE_TRACE=str(trace),
               IH_SQLITE_FAULT="", IH_SQLITE_READS="1")
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, env=env) as proc:
        try:
            yield proc, receive(proc, "ready"), trace
        finally:
            if proc.poll() is None:
                proc.kill()


def finish(proc, *, close=False):
    command = json.dumps({"op": "close"}) + "\n" if close else None
    output, _ = proc.communicate(command, timeout=30)
    expect((proc.returncode, output), (0, ""))


def measure_reads(trace, phases, name):
    # The worker flushes each trace row before replying and stays on stdin
    # until the test sends the next request. Snapshot at that boundary.
    if not trace.is_file():
        raise AssertionError(f"missing SQLite VFS trace: {trace}")
    calls = requested = 0
    queries = dict.fromkeys(("manifest", "slot_pages", "chunk_exts", "free_segs"), 0)
    with trace.open(encoding="utf-8") as rows:
        for row in rows:
            event = json.loads(row)
            if event["op"] == "select":
                queries[event["table"]] += 1
            elif event["op"] == "read":
                calls += 1
                requested += event["length"]
    for phase in phases.values():
        calls -= phase["calls"]
        requested -= phase["requested_bytes"]
        for table, count in phase["queries"].items():
            queries[table] -= count
    phases[name] = {"calls": calls, "requested_bytes": requested, "queries": queries}


def require_working_set(phases, payload):
    requested = sum(phase["requested_bytes"] for phase in phases.values())
    if phases["ready"]["requested_bytes"] <= 0 or requested >= payload // 8:
        raise AssertionError(f"expected working-set reads for {payload} bytes, got {phases}")


def verify_worker_reads(binary, size):
    with TemporaryDirectory() as scratch:
        directory = Path(scratch)
        (directory / "boot.js").write_text(
            f"globalThis.a = new Uint8Array({size}); "
            "a[0] = 3; a[a.length >> 1] = 7; a[a.length - 1] = 4; "
            "globalThis.scalar = 41; "
            "globalThis.thixotropeTakeOutbound = () => [scalar];",
            encoding="utf-8",
        )
        heap, predecessor, *_ = publish(binary, directory)
        eager_heap = directory / "eager.sqlite"
        shutil.copyfile(heap, eager_heap)

        eager = {}
        with traced_worker(binary, eager_heap, None, "eager") as (proc, ready, trace):
            measure_reads(trace, eager, "ready")
            expect(ready["token"], predecessor)
            observed, _ = request(proc, "eval", source=f"JSON.stringify({PROBE})")
            expect(json.loads(observed["result"]), [41, size, 3, 0, 0, 7, 0, 4])
            measure_reads(trace, eager, "verify_bytes")
            finish(proc)
        if eager["ready"]["requested_bytes"] < size:
            raise AssertionError(f"expected eager reads for {size} bytes, got {eager}")

        idle = {}
        with traced_worker(binary, heap, "resume", "idle") as (proc, ready, trace):
            measure_reads(trace, idle, "ready")
            expect(ready["token"], predecessor)
            finish(proc, close=True)
            measure_reads(trace, idle, "close")
        require_working_set(idle, size)
        expect(idle["close"]["calls"], 0)

        edit = {}
        with traced_worker(binary, heap, "resume", "edit") as (proc, ready, trace):
            measure_reads(trace, edit, "ready")
            expect(ready["token"], predecessor)
            delivered, _ = request(proc, "deliver", source="scalar++;")
            expect(json.loads(delivered["result"]), [42])
            measure_reads(trace, edit, "scalar_delivery")
            delivered, _ = request(proc, "deliver", source="a[a.length - 1]++;")
            expect(json.loads(delivered["result"]), [42])
            measure_reads(trace, edit, "sparse_edit")
            successor = ready["nextToken"]
            committed, _ = request(proc, "checkpoint", token=successor, close=False)
            expect(committed["token"], successor)
            measure_reads(trace, edit, "checkpoint")
            finish(proc, close=True)
            measure_reads(trace, edit, "close")
        require_working_set(edit, size)

        reopened = {}
        with traced_worker(binary, heap, "resume", "reopened") as (proc, ready, trace):
            measure_reads(trace, reopened, "ready")
            expect(ready["token"], successor)
            observed, _ = request(proc, "eval", source=f"JSON.stringify({PROBE})")
            expect(json.loads(observed["result"]), [42, size, 3, 0, 0, 7, 0, 5])
            measure_reads(trace, reopened, "verify_bytes")
            finish(proc, close=True)
            measure_reads(trace, reopened, "close")
        require_working_set(reopened, size)

        return {"payload_bytes": size, "standalone": eager, "idle": idle,
                "small_update": edit, "reopen": reopened}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", required=True, type=Path)
    binary = parser.parse_args().worker.resolve(strict=True)
    for mib in (16, 100):
        print(json.dumps(verify_worker_reads(binary, mib * 1024**2)), flush=True)


if __name__ == "__main__":
    main()
