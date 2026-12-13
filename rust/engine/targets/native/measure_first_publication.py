"""Compare disposable first-publication workers. See device-writes.md for the build."""

import argparse
from contextlib import closing
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
from shutil import copyfile
import sqlite3
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter_ns

from measure_sparse_checkpoint import LIMITS, expect, publish_closed
from test_worker_resume import check_ready, clean_exit, receive, request, send, worker

SIZE = 16 * 1024**2
BOOT = f"""
globalThis.data = new Uint8Array({SIZE});
data[0] = 3;
data[data.length - 1] = 4;
globalThis.events = [];
globalThis.thixotropeTakeOutbound = () => {{
  const batch = events;
  events = [];
  return batch;
}};
"""
EDIT = """
data[data.length - 1]++;
events.push(data.length, data[0], data[data.length - 1]);
Promise.resolve().then(() => events.push("job"));
"""


def count_io(records, *, closing):
    totals = {name: {"writes": 0, "bytes": 0, "syncs": 0}
              for name in ("main", "wal", "journal", "other")}
    if not records.endswith(b"\n"):
        raise ValueError("missing or truncated SQLite trace")
    locks = []
    for line in records.decode("ascii").splitlines():
        kind, op, size, rc = line.split("\t")
        expect(rc, "0")
        counts = totals[kind]
        if kind == "main" and op in ("lock", "unlock", "close"):
            locks.append([op, int(size)])
            continue
        if locks and locks[-1][0] in ("unlock", "close"):
            raise ValueError("SQLite released the writer before I/O finished")
        if op == "write" and int(size) > 0:
            counts["writes"] += 1
            counts["bytes"] += int(size)
        elif op == "sync" and size == "0":
            counts["syncs"] += 1
        else:
            raise ValueError(f"unexpected SQLite event {line}")
    if not any(t["syncs"] for t in totals.values()) or not totals["main"]["writes"]:
        raise ValueError("incomplete SQLite write or sync trace")
    # SQLite VFS lock levels NONE=0, SHARED=1, RESERVED=2, EXCLUSIVE=4.
    # With this bundled SQLite, closing WAL may reacquire EXCLUSIVE and
    # a rollback journal can step down through SHARED before final unlock.
    if closing:
        if records.splitlines()[-1] != b"main\tclose\t0\t0":
            raise ValueError("missing main file close")
        if locks not in ([["lock", 4], ["unlock", 0], ["close", 0]],
                         [["lock", 4], ["unlock", 1], ["unlock", 0], ["close", 0]]):
            raise ValueError(f"unexpected writer lock transitions {locks}")
    else:
        expect(locks, [["lock", 1], ["lock", 2], ["lock", 4]])
    totals["locks"] = locks
    return totals


def elapsed(start):
    return (perf_counter_ns() - start) / 1e6


def deliver(proc, last):
    reply = request(proc, op="deliver", source=EDIT)
    expect(json.loads(reply["result"]), [SIZE, 3, last, "job"])


def resume(binary, heap, token):
    start = perf_counter_ns()
    with worker(binary, heap, "resume") as proc:
        check_ready(proc, token)
        wake = elapsed(start)
        start = perf_counter_ns()
        deliver(proc, 6)
        first = elapsed(start)
        clean_exit(proc)
    return {"wake_ms": wake, "delivery_ms": first}


def trial(binary, reader, *, trace=False, stay_open=False):
    with TemporaryDirectory() as scratch:
        root = Path(scratch)
        (root / "boot.js").write_text(BOOT)
        private, heap, log = root / "private", root / "heap", root / "trace"
        env = dict(os.environ, IH_PUBLICATION_LOG=str(log)) if trace else None
        start = perf_counter_ns()
        with worker(binary, private, "create", env=env) as proc:
            ready = receive(proc, "ready")
            boot = elapsed(start)
            token = ready["nextToken"]
            seed = log.stat().st_size if trace else None
            deliver(proc, 5)
            if trace:
                # A rejected request must not consume the first checkpoint.
                send(proc, op="checkpoint", token=token, close="yes")
                receive(proc, "error")
                expect(log.stat().st_size, seed)
            if stay_open:
                reply = request(proc, op="checkpoint", token=token, close=False)
                expect(reply["token"], token)
                token = reply["nextToken"]
            start = perf_counter_ns()
            reply = request(proc, op="checkpoint", token=token, close=True)
            expect(reply["token"], token)
            clean_exit(proc)
        publish_closed(private, heap)
        publication = elapsed(start)
        with heap.open("rb") as db:
            # WAL read and write versions before a reader can change either.
            expect(db.read(20)[18:20], b"\x02\x02")
        if not trace:
            return {"boot_ms": boot, "publication_ms": publication, **resume(binary, heap, token)}
        # Give the unmodified reader only the main file before any other
        # connection can repair or reconfigure it. Do not time the copy.
        independent = root / "reader"
        independent.mkdir()
        copyfile(root / "boot.js", independent / "boot.js")
        resume(reader, copyfile(heap, independent / "heap"), token)
        resume(binary, heap, token)
        with closing(sqlite3.connect(heap)) as db:
            expect(db.execute("PRAGMA integrity_check").fetchall(), [("ok",)])
        raw = log.read_bytes()
        return {"seed": count_io(raw[:seed], closing=False), "checkpoint": count_io(raw[seed:], closing=True),
                "file_bytes": heap.stat().st_size}


def compare_probes(control, alternative):
    expect(alternative["seed"], control["seed"])
    expect(alternative["file_bytes"], control["file_bytes"])
    for trial_result, path, absent in ((control, "wal", "journal"),
                                       (alternative, "journal", "wal")):
        io = trial_result["checkpoint"]
        if not io[path]["writes"] or not io[path]["syncs"] or io[absent]["writes"]:
            raise ValueError("unexpected first publication journal activity")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory with four scratch executables")
    parser.add_argument("--pairs", type=int, default=10)
    args = parser.parse_args()
    if args.pairs < 2 or args.pairs % 2 or "IH_PUBLICATION_LOG" in os.environ:
        parser.error("use an even number of pairs >= 2 and unset IH_PUBLICATION_LOG")
    names = ("control", "alternative")
    binaries = {n + s: (args.directory / (n + s)).resolve(strict=True)
                for n in names for s in ("", "-io")}
    hashes = {n: sha256(path.read_bytes()).hexdigest() for n, path in binaries.items()}
    expect(len(set(hashes.values())), 4)
    control = binaries["control"]
    io = {n: trial(binaries[n + "-io"], control, trace=True) for n in names}
    compare_probes(io["control"], io["alternative"])
    cadence = [trial(binaries[n + "-io"], control, trace=True, stay_open=True) for n in names]
    expect(cadence[1], cadence[0])
    if cadence[0]["checkpoint"]["journal"]["writes"] or not cadence[0]["checkpoint"]["wal"]["writes"]:
        raise ValueError("nonclosing checkpoint must retain WAL")
    samples = [{n: trial(binaries[n], control) for n in (names if i % 2 == 0 else names[::-1])}
               for i in range(args.pairs)]
    medians = {n: {k: median(row[n][k] for row in samples) for k in samples[0][n]} for n in names}
    native = Path(__file__).resolve().parent
    sources = {path: sha256((native / path).read_bytes()).hexdigest() for path in (
        "experiments/first-publication.patch", "experiments/publication-io.c",
        "measure_first_publication.py", "measure_sparse_checkpoint.py", "test_worker_resume.py",
    )}
    print(json.dumps({"fixture_sha256": sources, "platform": platform.platform(), "limits": LIMITS, "array_bytes": SIZE,
                      "worker_sha256": hashes, "io": io, "cadence": cadence[0],
                      "medians": medians, "samples": samples}, indent=2))


if __name__ == "__main__":
    main()
