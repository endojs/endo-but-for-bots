"""Run alternating native SQLite sessions. Python 3.11+."""
import argparse
import csv
import hashlib
import random
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

CASES = [
    ("counter", 0, 1, 1, 40),
    ("counter", 0, 24, 1, 40),
    ("counter", 0, 24, 8, 40),
    ("compute", 32, 24, 1, 30),
    ("compute", 1024, 24, 1, 30),
    ("compute", 4096, 24, 1, 30),
    ("compute", 4096, 24, 8, 30),
    ("compute-reuse", 1024, 24, 1, 30),
    ("compute-reuse", 4096, 24, 1, 30),
    ("compute-reuse", 4096, 24, 8, 30),
    ("read", 128, 1, 1, 30),
    ("read", 1024, 1, 1, 30),
    ("read", 8192, 1, 1, 30),
    ("read", 32768, 1, 1, 30),
    ("read", 131072, 1, 1, 24),
    ("read", 1024, 24, 1, 30),
    ("read", 32768, 24, 1, 30),
    ("replace", 128, 1, 1, 30),
    ("replace", 1024, 1, 1, 30),
    ("replace", 8192, 1, 1, 30),
    ("replace", 32768, 1, 1, 30),
    ("replace", 131072, 1, 1, 24),
    ("replace", 1024, 24, 1, 30),
    ("replace", 32768, 24, 1, 30),
    ("replace", 32768, 24, 8, 30),
    ("gc", 128, 1, 1, 30),
    ("gc", 2048, 1, 1, 30),
    ("view", 1, 1, 1, 30),
    ("view", 100, 1, 1, 24),
    ("view-expando", 1, 1, 1, 30),
    ("view-expando", 100, 1, 1, 24),
    ("view-write", 1, 1, 1, 30),
    ("view-write", 100, 1, 1, 16),
    ("view-copy", 1, 1, 1, 30),
    ("view-copy", 100, 1, 1, 16),
]
HEADER = [
    "kind", "size", "deliveries", "batch", "sample", "engine", "order",
    "phase", "index", "ns", "units", "pi_read_records", "pi_written_records",
]
ENGINES = ("pi", "ih")


def child(binary, writer, metadata, cmd, path, timeout):
    kind, size, count, batch, _, engine, _ = metadata
    args = [binary, cmd, engine, path, kind, str(size), str(count), str(batch)]
    start = time.perf_counter_ns()
    result = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
    wall_ns = time.perf_counter_ns() - start
    for line in result.stdout.splitlines():
        fields = line.split(",")
        if len(fields) != 6:
            raise RuntimeError(line)
        writer.writerow([*metadata, f"{cmd}:{fields[0]}", *fields[1:]])
    writer.writerow([*metadata, f"{cmd}:wall", 0, wall_ns, 0, 0, 0])
    if result.returncode != (71 if cmd in {"interrupt", "lost"} else 0):
        writer.writerow([*metadata, f"{cmd}:failed", 0, 0, result.returncode, 0, 0])
        raise RuntimeError(f"{args!r}\n{result.stdout}{result.stderr}")


def record(initial, target):
    # The seed process explicitly closed its last handle. Copy the invariant
    # starting database outside the measurement, and reject stale sidecars.
    assert not Path(f"{initial}-wal").exists()
    assert not Path(f"{initial}-shm").exists()
    shutil.copyfile(initial, target)


def run(args):
    rng = random.Random(0)
    cases = [case for case in CASES
             if (not args.kinds or case[0] in args.kinds)
             and (not args.sizes or case[1] in args.sizes)]
    selected_engines = tuple(engine for engine in ENGINES if args.engine in (None, engine))
    if args.smoke:
        cases = [case for case in cases if case[1] <= 1024 and case[2] == 1]
    if not cases:
        raise ValueError("no cases selected")
    with tempfile.TemporaryDirectory(prefix="paired-sqlite-") as directory:
        scratch = Path(directory)
        with args.raw.open("w", newline="") as output:
            writer = csv.writer(output)
            writer.writerow(HEADER)
            # Both engines seed each distinct fixture once. The fixture copies
            # that precede fresh children also intentionally warm the OS cache.
            bases = {}
            for kind, size, count, batch, _ in cases:
                if (kind, size) in bases:
                    continue
                bases[kind, size] = {}
                engines = selected_engines if len(bases) % 2 else selected_engines[::-1]
                for order, engine in enumerate(engines):
                    base = scratch / f"{engine}-{kind}-{size}.sqlite"
                    meta = kind, size, count, batch, -1, engine, order
                    try:
                        child(args.binary, writer, meta, "seed", base, args.timeout)
                    except (RuntimeError, subprocess.TimeoutExpired) as err:
                        print(f"BLOCKED {meta} {err}", flush=True)
                        continue
                    bases[kind, size][engine] = base
                    byte_count = base.stat().st_size
                    writer.writerow([*meta, "seed:database-bytes", 0, 0, byte_count, 0, 0])
                    print(f"seeded {kind} {size} {engine} {byte_count} bytes", flush=True)
                output.flush()
            max_reps = args.rounds or max(c[-1] for c in cases)
            if args.smoke:
                max_reps = 1
            blocked = set()
            for sample in range(max_reps):
                shuffled = rng.sample(cases, len(cases))
                for kind, size, count, batch, reps in shuffled:
                    case = kind, size, count, batch
                    if sample >= reps or len(bases[kind, size]) != len(selected_engines) or case in blocked:
                        continue
                    engines = (selected_engines if (sample + cases.index((kind, size, count, batch, reps))) % 2
                               else selected_engines[::-1])
                    for order, engine in enumerate(engines):
                        base = bases[kind, size][engine]
                        target = scratch / "session.sqlite"
                        record(base, target)
                        meta = kind, size, count, batch, sample, engine, order
                        try:
                            child(args.binary, writer, meta, "session", target, args.timeout)
                            child(args.binary, writer, meta, "verify", target, args.timeout)
                        except (RuntimeError, subprocess.TimeoutExpired) as err:
                            print(f"BLOCKED {meta} {err}", flush=True)
                            blocked.add(case)
                        finally:
                            target.unlink()
                            for suffix in ("-wal", "-shm"):
                                sidecar = Path(f"{target}{suffix}")
                                if case in blocked:
                                    sidecar.unlink(missing_ok=True)
                                else:
                                    assert not sidecar.exists()
                if args.recovery and sample < 40:
                    for failure in ("interrupt", "lost"):
                        engines = selected_engines if (sample + (failure == "lost")) % 2 else selected_engines[::-1]
                        for order, engine in enumerate(engines):
                            base = bases["counter", 0][engine]
                            target = scratch / "recovery.sqlite"
                            record(base, target)
                            meta = "counter", 0, 1, 1, sample, engine, order
                            child(args.binary, writer, meta, failure, target, args.timeout)
                            child(args.binary, writer, meta, f"recover-{failure}", target, args.timeout)
                            target.unlink()
                            assert not Path(f"{target}-wal").exists()
                            assert not Path(f"{target}-shm").exists()
                output.flush()
                print(f"round {sample + 1}/{max_reps} complete", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("raw", type=Path)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--recovery", action="store_true")
    parser.add_argument("--engine", choices=ENGINES, help="run one engine for an explicitly unpaired control")
    parser.add_argument("--size", type=int, action="append", dest="sizes")
    parser.add_argument("--rounds", type=int, help="maximum repetitions per case")
    parser.add_argument("--timeout", type=float, default=120)
    parser.add_argument("kinds", nargs="*")
    args = parser.parse_intermixed_args()
    args.binary = args.binary.absolute()
    with args.binary.open("rb") as binary_file:
        binary_digest = hashlib.file_digest(binary_file, "sha256").hexdigest()
    print("binary", binary_digest, flush=True)
    run(args)


if __name__ == "__main__":
    main()
