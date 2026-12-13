"""Build a disposable production worker linked with a test-only SQLite VFS probe."""

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--target", help="Cargo target triple for a cross build")
    parser.add_argument("--cc", default="cc", help="C compiler for the same target")
    parser.add_argument("--sqlite-include", type=Path, help="directory containing sqlite3.h")
    args = parser.parse_args()
    output = args.output.resolve()
    fixture = Path(__file__).resolve().parent
    root = fixture.parents[3]
    worker = "thixotrope-ironhorse-worker"
    with tempfile.TemporaryDirectory(prefix="ih-sqlite-fault-") as directory:
        scratch = Path(directory)
        # Isolate the entire Cargo target tree, including fingerprints, so
        # subsequent normal builds can never reuse the instrumented artifact.
        obj = scratch / "probe.o"
        cc = [args.cc, "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]
        if args.sqlite_include:
            cc.extend(["-I", args.sqlite_include])
        subprocess.run([*cc, "-c", fixture / "sqlite-fault.c", "-o", obj], check=True)
        cargo = ["cargo", "rustc", "--release", "--locked", "--target-dir", scratch,
                 "-p", worker, "--bin", worker]
        artifacts = scratch
        if args.target:
            cargo.extend(["--target", args.target])
            artifacts /= args.target
        subprocess.run([*cargo, "--", "-C", f"link-arg={obj}"], cwd=root, check=True)
        shutil.copy2(artifacts / "release" / worker, output)


if __name__ == "__main__":
    main()
