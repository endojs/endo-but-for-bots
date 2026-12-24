"""Build and exercise private SQLite publication failures outside production."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

from recovery import NATIVE, PACKAGE, ROOT, verify_tap

FIXTURE = NATIVE / "experiments"
CRATE = "thixotrope-ironhorse-worker"


def build(directory, include, revision):
    """Use new sources and one isolated Cargo target. Never patch the checkout."""
    tree = directory / "sources"
    tree.mkdir()
    archive = directory / "sources.tar"
    subprocess.run(["git", "archive", "--output", archive, revision, "Cargo.toml",
                    "Cargo.lock", "rust-toolchain.toml", "rust"], cwd=ROOT, check=True)
    subprocess.run(["tar", "-xf", archive], cwd=tree, check=True)
    obj = directory / "publication-fault.o"
    cc = ["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]
    if include:
        cc.extend(["-I", include])
    subprocess.run([*cc, "-c", FIXTURE / "publication-fault.c", "-o", obj], check=True)

    def patch(name, reverse=False):
        subprocess.run(["git", "apply", *(["--reverse"] if reverse else []),
                        FIXTURE / name], cwd=tree, check=True)

    def compile_worker(name, probe=False):
        target = directory / "target"
        cmd = ["cargo", "rustc", "--release", "--locked", "--target-dir", target,
               "-p", CRATE, "--bin", CRATE]
        if probe:
            cmd.extend(["--", "-C", f"link-arg={obj}"])
        subprocess.run(cmd, cwd=tree, check=True)
        shutil.copy2(target / "release" / CRATE, directory / name)

    patch("publication-token.patch")
    compile_worker("control")
    patch("publication-token.patch", reverse=True)
    patch("first-publication.patch")
    compile_worker("candidate")
    patch("publication-cuts.patch")
    patch("publication-token.patch")
    compile_worker("faults", probe=True)


HOST_CASES = [f"native host first publication recovers after {step} fails"
              for step in ("heap-sync", "rename", "directory-sync")]
CUTS = ("before-delete", "after-delete", "before-wal", "after-wal",
        "before-close", "after-close", "close-busy", "wal-stat", "journal-stat")
REFUSALS = tuple(f"{phase}-{op}" for phase in ("seed", "delete", "checkpoint", "wal")
                 for op in ("write", "sync"))
WORKER_CASES = [f"native SQLite first publication recovers after {mode}" for mode in CUTS + REFUSALS]


def exercise(directory):
    executables = {name: directory / name for name in ("control", "candidate", "faults")}
    hashes = {key: sha256(path.read_bytes()).hexdigest() for key, path in executables.items()}
    if len(set(hashes.values())) != len(hashes):
        raise ValueError("expected three distinct release executables")
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(("IH_SQLITE_", "IH_PUBLICATION_"))}
    env.update(THIXOTROPE_IRONHORSE_WORKER=str(executables["candidate"]),
               IH_PUBLICATION_CONTROL_WORKER=str(executables["control"]),
               IH_PUBLICATION_TEST_WORKER=str(executables["faults"]))
    cases = HOST_CASES + WORKER_CASES
    tap = subprocess.run([*PACKAGE, "test:ironhorse", "--tap", "test/ironhorse/storage-faults.js",
                          *["--match=" + case for case in cases]],
                         cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True)
    print(tap.stdout, file=sys.stderr)
    tap.check_returncode()
    verify_tap(tap.stdout, cases)
    return {"worker_sha256": hashes, "host": HOST_CASES, "worker": WORKER_CASES}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sqlite-include", type=Path, help="directory containing sqlite3.h")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="ih-publication-") as scratch:
        directory = Path(scratch)
        revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        build(directory, args.sqlite_include, revision)
        report = exercise(directory)
        report["rust_revision"] = revision
        report["fixture_sha256"] = {
            name: sha256((FIXTURE / name).read_bytes()).hexdigest() for name in (
                "first-publication.patch", "publication-cuts.patch", "publication-token.patch",
                "publication-fault.c",
            )
        }
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
