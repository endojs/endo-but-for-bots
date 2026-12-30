"""Compare checkpoint replies after changing one entry of a small retained array."""

import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import shutil
import sqlite3
from statistics import median
from tempfile import TemporaryDirectory

from measure_sparse_checkpoint import expect, publish, request, worker

COUNT = 100_000
EDIT = "small[1] = 29;"
CHECK = f"""
globalThis.denseOk = dense.length === {COUNT};
for (let i = 0; i < {COUNT}; i++) {{
    if (dense[i] !== i) {{ denseOk = false; break; }}
}}
"""
BOOT = f"""
globalThis.dense = [];
for (let i = 0; i < {COUNT}; i++) dense.push(i);
globalThis.small = [11, 22, 33];
globalThis.denseOk = null;
globalThis.thixotropeTakeOutbound = () =>
    [dense.length, dense[0], dense[50000], dense[{COUNT - 1}], small[0], small[1], small[2], denseOk];
"""
MARKER = [COUNT, 0, 50000, COUNT - 1, 11, 29, 33]
BUILDS = ("before", "after")
SECTIONS = {"ARRY": 6, "METR": 5}


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def sections(heap):
    with closing(sqlite3.connect(heap.as_uri() + "?mode=ro", uri=True)) as db:
        return {
            name: db.execute("SELECT bytes FROM small_sections WHERE id = ?", (id_,)).fetchone()[0]
            for name, id_ in SECTIONS.items()
        }


def trial(binary, seed, token, reference):
    with TemporaryDirectory(dir=seed.parent) as scratch:
        directory = Path(scratch)
        heap = directory / "heap"
        shutil.copyfile(seed, heap)
        shutil.copyfile(seed.parent / "boot.js", directory / "boot.js")
        with worker(binary, directory, heap, "resume") as (proc, ready, _):
            expect(ready["token"], token)
            delivery, _ = request(proc, "deliver", source=EDIT)
            expect(json.loads(delivery["result"]), MARKER + [None])
            commit, checkpoint_ms = request(
                proc, "checkpoint", token=ready["nextToken"], close=False
            )
            expect(commit["token"], ready["nextToken"])
        committed_sections = sections(heap)
        if reference is not None:
            for name in SECTIONS:
                if committed_sections[name] != reference[name]:
                    raise AssertionError(f"{name} checkpoint bytes differ for {binary}")
        with worker(binary, directory, heap, "resume") as (proc, ready, _):
            expect(ready["token"], commit["token"])
            result, _ = request(proc, "deliver", source=CHECK)
            expect(json.loads(result["result"]), MARKER + [True])
        return checkpoint_ms, committed_sections


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--after", required=True, type=Path)
    parser.add_argument("--samples", type=int, default=10)
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    workers = {build: getattr(args, build).resolve(strict=True) for build in BUILDS}

    with TemporaryDirectory() as scratch:
        directory = Path(scratch)
        (directory / "boot.js").write_text(BOOT, encoding="utf-8")
        seed, token, *_ = publish(workers["before"], directory)
        seed_sections = sections(seed)
        warmup_before, reference = trial(workers["before"], seed, token, None)
        warmup_after, _ = trial(workers["after"], seed, token, reference)
        if seed_sections["ARRY"] == reference["ARRY"]:
            raise AssertionError("small edit left ARRY bytes unchanged")
        pairs = []
        timings = {build: [] for build in BUILDS}
        for index in range(args.samples):
            order = BUILDS if index % 2 == 0 else BUILDS[::-1]
            pair = []
            for build in order:
                elapsed, _ = trial(workers[build], seed, token, reference)
                timings[build].append(elapsed)
                pair.append({"build": build, "checkpoint_ms": elapsed})
            pairs.append(pair)
        print(json.dumps({
            "worker_sha256": {build: sha256(path.read_bytes()) for build, path in workers.items()},
            "seed_sha256": sha256(seed.read_bytes()),
            "committed_sections": {
                name: {"bytes": len(data), "sha256": sha256(data)}
                for name, data in reference.items()
            },
            "warmup_ms": {"before": warmup_before, "after": warmup_after},
            "pairs": pairs,
            "summary": {
                build: {"median_checkpoint_ms": median(values), "sample_count": len(values)}
                for build, values in timings.items()
            },
        }))


if __name__ == "__main__":
    main()
