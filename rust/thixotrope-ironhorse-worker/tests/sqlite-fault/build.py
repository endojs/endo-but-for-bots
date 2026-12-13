"""Build a disposable production worker linked with a test-only SQLite VFS probe."""

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    output = parser.parse_args().output.resolve()
    fixture = Path(__file__).resolve().parent
    root = fixture.parents[3]
    worker = "thixotrope-ironhorse-worker"
    with tempfile.TemporaryDirectory(prefix="ih-sqlite-fault-") as directory:
        scratch = Path(directory)
        # Isolate the entire Cargo target tree, including fingerprints, so
        # subsequent normal builds can never reuse the instrumented artifact.
        obj = scratch / "probe.o"
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                        "-c", fixture / "sqlite-fault.c",
                        "-o", obj], check=True)
        subprocess.run(["cargo", "rustc", "--release", "--locked", "--target-dir",
                        scratch, "-p", worker, "--bin", worker, "--",
                        "-C", f"link-arg={obj}"], cwd=root, check=True)
        shutil.copy2(scratch / "release" / worker, output)


if __name__ == "__main__":
    main()
