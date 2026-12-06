#!/usr/bin/env python3
"""Replay the pinned D2 physical installer work experiment in a disposable engine tree."""

import argparse
import difflib
import json
from pathlib import Path
import subprocess
import tempfile


PACKET = Path(__file__).resolve().parent
LIBRARIES = ("ironhorse_vm", "ironhorse_compile", "ironhorse_snapshot")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("variant", choices=("before", "after"), nargs="?", default="before")
    options = parser.parse_args()
    prefix = "after-" if options.variant == "after" else ""
    base = (PACKET / f"{prefix}base.txt").read_text().strip()
    repo = subprocess.check_output(
        ["git", "rev-parse", "--show-toplevel"], cwd=PACKET, text=True,
    ).strip()
    with tempfile.TemporaryDirectory(prefix="ironhorse-d2-installer-work-") as temp:
        checkout = Path(temp)
        archive = checkout / "engine.tar"
        subprocess.run(
            ["git", "archive", "--output", str(archive), base, "rust/engine"],
            cwd=repo,
            check=True,
        )
        subprocess.run(["tar", "-xf", archive], cwd=checkout, check=True)
        subprocess.run(
            ["git", "apply", PACKET / f"{prefix}instrumentation.patch"],
            cwd=checkout,
            check=True,
        )

        engine = checkout / "rust/engine"
        build = subprocess.run(
            [
                "cargo", "build", "--offline", "--locked", "--jobs", "4",
                "-p", "ironhorse-vm", "-p", "ironhorse-compile",
                "-p", "ironhorse-snapshot",
                "--features", "deterministic-math,unchecked-tooling",
                "--target-dir", str(engine / "target"),
                "--message-format=json",
            ],
            cwd=engine,
            capture_output=True,
            text=True,
        )
        if build.returncode:
            raise SystemExit(build.stderr + build.stdout)

        libraries = {}
        for line in build.stdout.splitlines():
            event = json.loads(line)
            if event["reason"] != "compiler-artifact":
                continue
            for path in event["filenames"]:
                if path.endswith(".rlib"):
                    libraries[event["target"]["name"]] = path

        probe = checkout / "probe"
        command = [
            "rustc", "--edition=2021", str(PACKET / "probe.rs"),
            "-L", f"dependency={engine / 'target/debug/deps'}",
            "-o", str(probe),
        ]
        for name in LIBRARIES:
            command.extend(("--extern", f"{name}={libraries[name]}"))
        subprocess.run(command, cwd=engine, check=True)
        result = subprocess.run(
            [probe], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )

    print(result.stdout, end="")
    if result.returncode:
        raise SystemExit(result.returncode)
    saved = (PACKET / f"{prefix}observations.txt").read_text()
    if result.stdout != saved:
        raise SystemExit("".join(difflib.unified_diff(
            saved.splitlines(keepends=True),
            result.stdout.splitlines(keepends=True),
            fromfile="saved trace",
            tofile="reproduced trace",
        )))


if __name__ == "__main__":
    main()
