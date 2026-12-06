"""Time already provisioned VMs without SQLite."""
import argparse
import csv
import hashlib
import subprocess
from pathlib import Path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("raw", type=Path)
    args = parser.parse_args()
    with args.binary.open("rb") as binary:
        print("binary", hashlib.file_digest(binary, "sha256").hexdigest(), flush=True)

    with args.raw.open("w", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(["iterations", "binding", "sample", "engine", "phase", "turn", "ns", "units"])
        for sample in range(30):
            for iterations in (1024, 4096):
                for binding in ("per-iteration", "reuse"):
                    engines = ("pi", "ih") if (sample + (binding == "reuse")) % 2 else ("ih", "pi")
                    for engine in engines:
                        child = subprocess.run(
                            [args.binary.absolute(), engine, str(iterations), binding],
                            capture_output=True, text=True, timeout=30, check=True,
                        )
                        for line in child.stdout.splitlines():
                            writer.writerow([iterations, binding, sample, engine, *line.split(",")])
                out.flush()


if __name__ == "__main__":
    main()
