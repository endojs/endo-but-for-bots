"""Compare 24 SQLite-backed churn deliveries at three explicit GC cadences."""
import argparse
import csv
import hashlib
import subprocess
import tempfile
from pathlib import Path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("raw", type=Path)
    args = parser.parse_args()
    with args.binary.open("rb") as binary:
        print("binary", hashlib.file_digest(binary, "sha256").hexdigest(), flush=True)
    with args.raw.open("w", newline="") as out, tempfile.TemporaryDirectory() as directory:
        writer = csv.writer(out)
        writer.writerow(["cadence", "sample", "engine", "delivery_ns", "delivery_publish_ns",
                         "gc_ns", "gc_publish_ns", "units", "session_ns"])
        for sample in range(16):
            for cadence in (0, 12, 4):
                engines = ("pi", "ih") if (sample + (cadence == 12)) % 2 else ("ih", "pi")
                for engine in engines:
                    path = Path(directory) / "run.sqlite"
                    child = subprocess.run(
                        [args.binary.absolute(), engine, path, str(cadence)],
                        capture_output=True, text=True, timeout=30, check=True,
                    )
                    writer.writerow([cadence, sample, engine, *child.stdout.strip().split(",")])
                    path.unlink()
            out.flush()


if __name__ == "__main__":
    main()
