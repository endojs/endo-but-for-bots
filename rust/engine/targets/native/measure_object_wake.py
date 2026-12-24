"""Compare uninstrumented release workers on the IH-RECOVERY-OBJECTS-1 wake vectors.

From the repository root, run with --baseline and --candidate release workers.
The baseline publishes one closed seed per shape. Each trial restores a copy
before starting the worker. File caches stay warm, and timing ends before
validation or close. Build both optional probe workers with the same SQL
observer, even when the older production revision predates the observer.
"""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

from measure_sparse_checkpoint import LIMITS, PROFILE, expect, receive, request
from test_worker_objects import COUNT, SHAPES, measure_object_probe, seed_objects
from test_worker_reads import finish

SAMPLES = 10
BUILDS = ("baseline", "candidate")
FIELDS = ("ready_ms", "first_reply_ms")


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def trial(binary, seed, token, digest):
    with TemporaryDirectory(dir=seed.parent) as scratch:
        directory = Path(scratch)
        heap = directory / "heap"
        shutil.copyfile(seed, heap)
        command = [
            binary, heap, PROFILE, directory / "lease",
            json.dumps(dict(LIMITS, heapMode="resume")), seed.parent / "boot.js",
        ]
        start = perf_counter()
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True) as proc:
            try:
                ready = receive(proc, "ready")
                ready_ms = (perf_counter() - start) * 1000
                delivery, _ = request(proc, "deliver", source="void 0;")
                first_reply_ms = (perf_counter() - start) * 1000
                expect(ready["token"], token)
                expect(json.loads(delivery["result"]), [COUNT - 1])
                finish(proc, close=True)
            finally:
                if proc.poll() is None:
                    proc.kill()
        for suffix in ("-wal", "-journal", "-shm"):
            expect(heap.with_name(heap.name + suffix).exists(), False)
        expect(sha256(heap), digest)
        return {"ready_ms": ready_ms, "first_reply_ms": first_reply_ms}


def check_probe_controls(phases):
    """An older VFS-only probe can report file traffic but zero SQL activity."""
    reads = phases["ready"]
    if not reads["calls"] or not reads["requested_bytes"] or not all(
            reads["queries"].get(table, 0) > 0
            for table in ("manifest", "slot_pages", "chunk_exts", "free_segs")):
        raise ValueError("missing file or SQL observations at ready, use the same probe for both builds")


def measure_shape(shape, binaries, probes, samples):
    with TemporaryDirectory() as scratch:
        seed, token = seed_objects(binaries["baseline"], Path(scratch), shape)
        digest = sha256(seed)
        report = {
            "seed_sha256": digest,
            "database_bytes": seed.stat().st_size,
            "token": token,
        }
        if probes:
            report["probes"] = {
                build: measure_object_probe(probes[build], seed, token)
                for build in BUILDS
            }
            for phases in report["probes"].values():
                check_probe_controls(phases)

        report["warmup"] = {
            build: trial(binaries[build], seed, token, digest) for build in BUILDS
        }
        pairs = []
        timings = {build: [] for build in BUILDS}
        for index in range(samples):
            order = BUILDS if index % 2 == 0 else BUILDS[::-1]
            pair = []
            for build in order:
                result = trial(binaries[build], seed, token, digest)
                timings[build].append(result)
                pair.append({"build": build, **result})
            pairs.append(pair)
        report["pairs"] = pairs
        report["summary"] = {
            build: {
                "sample_count": len(results),
                **{field: median(result[field] for result in results) for field in FIELDS},
            }
            for build, results in timings.items()
        }
        expect(sha256(seed), digest)
        return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    parser.add_argument("--baseline-probe", type=Path)
    parser.add_argument("--candidate-probe", type=Path)
    parser.add_argument("--samples", type=int, default=SAMPLES)
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    if (args.baseline_probe is None) != (args.candidate_probe is None):
        parser.error("--baseline-probe and --candidate-probe must be used together")
    binaries = {build: getattr(args, build).resolve(strict=True) for build in BUILDS}
    probes = {
        build: getattr(args, f"{build}_probe").resolve(strict=True) for build in BUILDS
    } if args.baseline_probe else {}
    report = {
        "platform": platform.platform(),
        "worker_sha256": {build: sha256(path) for build, path in binaries.items()},
        "objects_per_shape": COUNT,
        "profile": PROFILE,
        "limits": LIMITS,
        "shapes": {
            shape: measure_shape(shape, binaries, probes, args.samples) for shape in SHAPES
        },
    }
    if probes:
        report["probe_sha256"] = {build: sha256(path) for build, path in probes.items()}
    print(json.dumps(report))


if __name__ == "__main__":
    main()
