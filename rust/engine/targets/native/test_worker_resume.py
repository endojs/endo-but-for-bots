"""Compare supervised demand restore with standalone eager restore.

Run against the ordinary release worker from the repository root:
    python3 -B rust/engine/targets/native/test_worker_resume.py --worker <binary>
"""

import argparse
from contextlib import closing, contextmanager
import json
from pathlib import Path
import select
import shutil
import sqlite3
import subprocess
from tempfile import TemporaryDirectory

from measure_sparse_checkpoint import LIMITS, expect

TIMEOUT = 30
BOOT = """
globalThis.count = 0;
globalThis.bytes = new Uint8Array(512 * 1024);
bytes.fill(77);
globalThis.frames = [];
globalThis.thixotropeTakeOutbound = () => {
    const batch = frames;
    frames = [];
    return batch;
};
globalThis.registry = new FinalizationRegistry(held => {
    frames.push('final:' + held);
    Promise.resolve().then(() => frames.push('cleanup-job'));
});
globalThis.dispatch = () => {
    count++;
    bytes[bytes.length - 1] += count;
    frames.push('sync:' + bytes[bytes.length - 1]);
    Promise.resolve().then(() => {
        frames.push('job:' + count);
        registry.register({}, 'gone');
    });
};
"""
DELIVERY = {"op": "deliver", "source": "dispatch()"}
STATE = "JSON.stringify([count, bytes[bytes.length - 1], frames])"


@contextmanager
def worker(binary, heap, mode=None, *, env=None):
    limits = dict(LIMITS)
    if mode is not None:
        limits["heapMode"] = mode
    command = [binary, heap, "resume-parity", heap.parent / "lease",
               json.dumps(limits), heap.parent / "boot.js"]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True, env=env) as proc:
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.kill()


def send(proc, **fields):
    proc.stdin.write(json.dumps(fields) + "\n")
    proc.stdin.flush()


def receive(proc, *ops):
    if not select.select([proc.stdout], [], [], TIMEOUT)[0]:
        raise RuntimeError(f"timed out waiting for {ops}")
    line = proc.stdout.readline()
    if not line:
        _, diagnostic = proc.communicate(timeout=TIMEOUT)
        raise RuntimeError(f"expected {ops}, exit status {proc.returncode}: {diagnostic}")
    response = json.loads(line)
    if response["op"] not in ops:
        raise AssertionError(f"expected {ops}, got {response}")
    return response


def request(proc, **fields):
    send(proc, **fields)
    return receive(proc, "result")


def clean_exit(proc):
    proc.stdin.close()
    status = proc.wait(timeout=TIMEOUT)
    expect((status, proc.stdout.read(), proc.stderr.read()), (0, "", ""))


def failed_exit(proc):
    # Keep stdin open until the worker exits. EOF would otherwise allow a
    # worker that ignored the request to exit through the disconnect path.
    status = proc.wait(timeout=TIMEOUT)
    expect(proc.stdout.read(), "")
    diagnostic = proc.stderr.read()
    if status == 0 or not diagnostic:
        raise AssertionError(f"expected worker failure, got {status}: {diagnostic}")
    return diagnostic


def check_ready(proc, token):
    ready = receive(proc, "ready")
    expect(ready["token"], token)
    expect(ready["features"], ["deliver-v1"])
    return ready


def checkpoint(proc, ready, *, close):
    token = ready["nextToken"]
    expect(request(proc, op="checkpoint", token=token, close=close)["token"], token)
    return token


def manifest(heap):
    with closing(sqlite3.connect(heap)) as db:
        return db.execute("SELECT value FROM meta WHERE key = 'manifest'").fetchone()[0]


def delivery_attempt(binary, heap, mode, token, budget):
    with worker(binary, heap, mode) as proc:
        check_ready(proc, token)
        send(proc, **DELIVERY, budget=str(budget))
        reply = receive(proc, "result", "fatal")
        if reply["op"] == "fatal":
            diagnostic = failed_exit(proc)
            if "MeterAbort" not in reply["message"] or reply["message"] not in diagnostic:
                raise AssertionError(f"expected budget exhaustion, got {reply}: {diagnostic}")
        else:
            clean_exit(proc)
        return reply


def verify_delivery_parity(binary, seed, token):
    eager = shutil.copyfile(seed, seed.with_name("eager.sqlite"))
    supervised = shutil.copyfile(seed, seed.with_name("supervised.sqlite"))

    # Locate adjacent refusing and passing budgets on the eager copy. The
    # actual boundary can move when instruction or compilation costs change.
    low, high = 1, 1024
    expect(delivery_attempt(binary, eager, None, token, low)["op"], "fatal")
    expect(delivery_attempt(binary, eager, None, token, high)["op"], "result")
    while high - low > 1:
        middle = (low + high) // 2
        if delivery_attempt(binary, eager, None, token, middle)["op"] == "result":
            high = middle
        else:
            low = middle
    eager_failure = delivery_attempt(binary, eager, None, token, low)
    expect(eager_failure["op"], "fatal")
    expect(delivery_attempt(binary, supervised, "resume", token, low), eager_failure)
    expect(manifest(eager), manifest(seed))
    expect(manifest(supervised), manifest(seed))

    # Exact JSON reply parity covers delivery, the Promise job, the
    # finalizer and the job scheduled by the finalizer, in that order.
    expected = {"op": "result", "result": '["sync:78","job:1","final:gone","cleanup-job"]'}
    for heap, mode in ((eager, None), (supervised, "resume")):
        with worker(binary, heap, mode) as proc:
            ready = check_ready(proc, token)
            expect(request(proc, **DELIVERY, budget=str(high)), expected)
            successor = checkpoint(proc, ready, close=False)
            clean_exit(proc)
        if successor == token:
            raise AssertionError("the checkpoint did not advance the token")
        with worker(binary, heap, mode) as proc:
            check_ready(proc, successor)
            expect(request(proc, op="eval", source=STATE)["result"], "[1,78,[]]")
            clean_exit(proc)
    return high


def verify_missing_extent(binary, seed, token):
    damaged = shutil.copyfile(seed, seed.with_name("missing.sqlite"))
    with closing(sqlite3.connect(damaged)) as db, db:
        rows = db.execute("SELECT ext, bytes FROM chunk_exts ORDER BY ext").fetchall()
        # Select an interior extent entirely inside the known buffer
        # payload. Its absent bytes are neither allocator metadata nor a tail.
        missing = next(ext for ext, data in rows[1:-1] if data == b"M" * len(data))
        expect(db.execute("DELETE FROM chunk_exts WHERE ext = ?", (missing,)).rowcount, 1)
    committed = manifest(seed)
    expect(manifest(damaged), committed)

    missing_row = f'MissingRow("chunk extent", {missing})'
    with worker(binary, damaged) as proc:
        diagnostic = failed_exit(proc)
        if json.dumps(f"restore: {missing_row}") not in diagnostic:
            raise AssertionError(f"expected eager restore to reject the missing row: {diagnostic}")

    with worker(binary, damaged, "resume") as proc:
        check_ready(proc, token)
        clean_exit(proc)
    expect(manifest(damaged), committed)

    with worker(binary, damaged, "resume") as proc:
        check_ready(proc, token)
        expect(request(proc, op="eval", source="count + 2")["result"], "2")
        # Speculatively mutate before touching the missing extent. The
        # failure is a host storage fault, so there must be no guest reply.
        send(proc, op="eval", source="""
            count = 1000;
            let total = 0;
            for (let i = 0; i < bytes.length; i += 1024) total += bytes[i];
            total;
        """)
        diagnostic = failed_exit(proc)
        if f"worker storage failure: {missing_row}" not in diagnostic:
            raise AssertionError(f"expected a demand read failure: {diagnostic}")

    expect(manifest(damaged), committed)
    with worker(binary, damaged, "resume") as proc:
        check_ready(proc, token)
        expect(request(proc, op="eval", source="count")["result"], "0")
        clean_exit(proc)
    with closing(sqlite3.connect(damaged)) as db:
        expect(db.execute("SELECT bytes FROM chunk_exts WHERE ext = ?", (missing,)).fetchone(),
               None)
    return missing


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", type=Path, required=True)
    binary = parser.parse_args().worker.resolve(strict=True)
    with TemporaryDirectory(prefix="ironhorse-resume-") as directory:
        directory = Path(directory)
        (directory / "boot.js").write_text(BOOT, encoding="utf-8")
        seed = directory / "seed.sqlite"
        with worker(binary, seed, "create") as proc:
            token = checkpoint(proc, receive(proc, "ready"), close=True)
            clean_exit(proc)
        expect(seed.with_name("seed.sqlite-wal").exists(), False)
        budget = verify_delivery_parity(binary, seed, token)
        missing = verify_missing_extent(binary, seed, token)
        print(json.dumps({"delivery_pass_budget": budget, "delivery_fail_budget": budget - 1,
                          "missing_extent": missing}))


if __name__ == "__main__":
    main()
