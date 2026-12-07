#!/usr/bin/env python3
"""Build and compare pinned native delivery readers on disposable SQLite histories."""

import argparse
import hashlib
import json
import os
import shutil
from pathlib import Path
import subprocess
import tempfile


BASELINE = "1667a21843c8f212cc0d3292c72db30adb9b3ac3"
CANDIDATE = "81420bd8baf1782cc0dafc1dadf5272f0c173039"
TEST = "ironhorse_authorized_child_delivery"
TEST_PATH = Path("rust/endo/tests") / f"{TEST}.rs"
HERE = Path(__file__).resolve().parent
XS_BUNDLES = (
    "archive_text_endowments.js", "ses_boot.js", "worker_bootstrap.js", "daemon_bootstrap.js",
)


def digest(path):
    with path.open("rb") as binary:
        return hashlib.file_digest(binary, "sha256").hexdigest()


def git(repo, *args):
    return subprocess.check_output(["git", *args], cwd=repo)


def archive(repo, destination, revision, *paths):
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryFile() as stream:
        subprocess.run(
            ["git", "archive", revision, *paths], cwd=repo, stdout=stream, check=True,
        )
        stream.seek(0)
        subprocess.run(["tar", "-xf", "-", "-C", str(destination)], stdin=stream, check=True)


def prepare(repo, root, revision, successor):
    archive(repo, root, revision)
    moddable = git(repo, "rev-parse", f"{revision}:c/moddable").decode().strip()
    archive(repo / "c/moddable", root / "c/moddable", moddable, "xs")
    for name in XS_BUNDLES:
        relative_path = Path("rust/endo/xsnap/src") / name
        shutil.copyfile(repo / relative_path, root / relative_path)
    expected = "successor" if successor else "historical"
    print(f"{expected} source={revision} moddable={moddable}", flush=True)
    bridge = (root / TEST_PATH).with_suffix("") / "reader_boundary.rs"
    constructor = (
        "super::explicit_root_throw::successor_program()" if successor else "Packet::frozen().program()"
    )
    source = (HERE / "bridge.rs").read_text()
    if successor:
        source = source.replace("Limits, Packet, Program", "Limits, Program")
    bridge.write_text(
        f"{source}\nconst SUCCESSOR: bool = {str(successor).lower()};\n\n"
        f"fn reader_program() -> Program {{ {constructor} }}\n"
    )
    test_path = root / TEST_PATH
    test_path.write_text(
        test_path.read_text()
        + f'\n#[path = "{TEST}/reader_boundary.rs"]\nmod reader_boundary;\n'
    )


def build(root, target, jobs):
    env = dict(
        os.environ,
        CARGO_TARGET_DIR=str(target),
        CARGO_BUILD_BUILD_DIR=str(target),
        CARGO_INCREMENTAL="0",
        CARGO_PROFILE_DEV_DEBUG="0",
        CARGO_PROFILE_TEST_DEBUG="0",
    )
    completed = subprocess.run(
        [
            "cargo", "test", "--locked", "--offline", "--jobs", str(jobs),
            "-p", "endo", "--features", "native-delivery,publication-test-hooks",
            "--test", TEST, "--no-run", "--message-format=json-render-diagnostics",
        ],
        cwd=root, env=env, stdout=subprocess.PIPE, text=True,
    )
    executables = []
    for line in completed.stdout.splitlines():
        row = json.loads(line)
        if row["reason"] == "compiler-artifact" and row["target"]["name"] == TEST:
            executables.append(Path(row["executable"]))
        elif row["reason"] == "compiler-message":
            print(row["message"].get("rendered") or row["message"]["message"], flush=True)
    completed.check_returncode()
    executable, = executables
    return executable


def run(binary, action, path):
    env = dict(
        os.environ,
        IH_EXPLICIT_READER_TEST_ACTION=action,
        IH_EXPLICIT_READER_TEST_PATH=str(path),
    )
    result = subprocess.run(
        [str(binary), "--exact", "reader_boundary::reader_boundary_worker", "--nocapture"],
        env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    if result.returncode:
        raise RuntimeError(result.stdout)
    reports = [
        line.removeprefix("READER_RESULT ") for line in result.stdout.splitlines()
        if line.startswith("READER_RESULT ")
    ]
    report, = reports
    print(f"{binary.name} -> {path.name} {report}", flush=True)
    return report


def closed_state(database):
    members = sorted(database.parent.glob(database.name + "*"))
    assert members == [database], members
    return {member.name: digest(member) for member in members}


def main():
    if not __debug__:
        raise RuntimeError("Run this qualification without Python optimization.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=HERE.parents[6])
    parser.add_argument("--jobs", default=8, type=int)
    args = parser.parse_args()
    repo = args.repo.resolve()
    print(subprocess.check_output(["rustc", "-vV"], cwd=repo, text=True), end="", flush=True)
    print(f"bridge sha256={digest(HERE / 'bridge.rs')}", flush=True)
    for name in XS_BUNDLES:
        print(f"XS bundle {name} sha256={digest(repo / 'rust/endo/xsnap/src' / name)}", flush=True)
    with tempfile.TemporaryDirectory(prefix="ih-explicit-root-reader-") as temp:
        directory = Path(temp)
        binaries = {}
        databases = {}
        for label, revision, successor in [
            ("historical", BASELINE, False),
            ("successor", CANDIDATE, True),
        ]:
            root = directory / f"{label}-source"
            prepare(repo, root, revision, successor)
            executable = build(root, directory / f"{label}-cargo-target", args.jobs)
            binary = directory / label
            shutil.copyfile(executable, binary)
            binary.chmod(0o700)
            binaries[label] = binary
            print(f"{label} executable sha256={digest(binary)}", flush=True)
            databases[label] = directory / f"{label}.sqlite"

        for label in binaries:
            expected_input = "throw" if label == "successor" else "point"
            assert run(binaries[label], "create", databases[label]).startswith(
                f"create frontier=1 input={expected_input} ",
            )
        for foreign, local in [("successor", "historical"), ("historical", "successor")]:
            database = databases[local]
            before = closed_state(database)
            assert run(binaries[foreign], "refuse", database) == "typed SignatureMismatch"
            assert closed_state(database) == before
            print(f"{local} closed database unchanged sha256={before[database.name]}", flush=True)
        for label in binaries:
            expected_input = "readThrowWrite" if label == "successor" else "point"
            assert run(binaries[label], "advance", databases[label]).startswith(
                f"advance frontier=2 input={expected_input} ",
            )
            assert run(binaries[label], "inspect", databases[label]) == "inspect frontier=2"
        print("Both own readers advanced; both cross-reader opens refused without writes.", flush=True)


if __name__ == "__main__":
    main()
