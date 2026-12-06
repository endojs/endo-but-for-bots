#!/usr/bin/env python3
"""Build paired clean and disposable instrumented M4R1 release probes."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile

HERE = Path(__file__).resolve().parent
NATIVE = HERE.parents[1]
sys.path.insert(0, str(NATIVE))
import check
import workflow

ROOT = workflow.ROOT
BASE = "4b435848da1dc058cd52bf2df21f2a29199a9e6b"
FEATURES = ["native-delivery"]
TARGET = "ironhorse_reference_wake"
COMMAND = ["cargo", "+1.91.1", "test", "--offline", "--locked", "--release", "-p",
           "endo", "--features", ",".join(FEATURES), "--test", TARGET,
           "--no-run", "--message-format=json"]
TEST = ["--exact", "reference_wake_matrix", "--ignored", "--nocapture"]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def command(args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def validate_packet():
    entries = {}
    for line in (HERE / "packet.sha256").read_text().splitlines():
        expected, name = line.split()
        require(name in {"native-wake-observer.md", "native-wake-startup.md"}
                and name not in entries, "unexpected packet entry")
        entries[name] = digest(NATIVE.parents[1] / "spec/registries" / name)
        require(entries[name] == expected, f"{name} changed")
    require(len(entries) == 2, "missing packet entry")


def identity():
    validate_packet()
    xs = ROOT / "c/moddable"
    expected = command(["git", "ls-tree", BASE, "c/moddable"]).split()[2]
    require(command(["git", "rev-parse", "HEAD"], xs) == expected,
            "Moddable checkout differs from the pinned SDK")
    require(not command(["git", "status", "--porcelain"], xs), "dirty Moddable checkout")
    return {
        "base": BASE,
        "verifier": digest(NATIVE / "workflow.py"),
        "environment": {k: v for k, v in os.environ.items()
                        if k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER",
                                 "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_TARGET", "CFLAGS", "CC",
                                 "CXXFLAGS", "CXX", "AR", "LDFLAGS", "SDKROOT",
                                 "MACOSX_DEPLOYMENT_TARGET") or k.startswith("CARGO_PROFILE_")},
        "moddable": expected,
        "generated": {p: digest(ROOT / p) for p in sorted(workflow.DELIVERY_GENERATED)},
        "inputs": {p: digest(HERE / p) for p in
                   ("run.py", "check.py", "packet.sha256", "observer.patch")},
        "platform": platform.platform(),
        "rustc": command(["rustc", "+1.91.1", "-vV"]),
        "cargo": command(["cargo", "+1.91.1", "-vV"]),
        "build": COMMAND, "test": TEST,
    }


def prepare(folder):
    folder.mkdir()
    with subprocess.Popen(["git", "archive", BASE, "Cargo.toml", "Cargo.lock", "rust"],
                          cwd=ROOT, stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode="r|") as archive:
            archive.extractall(folder, filter="data")
        require(proc.wait() == 0, "source archive failed")
    (folder / "c").mkdir()
    (folder / "c/moddable").symlink_to(ROOT / "c/moddable", target_is_directory=True)
    for path in workflow.DELIVERY_GENERATED:
        shutil.copyfile(ROOT / path, folder / path)


def build(folder, output, env):
    with (output / "build.jsonl").open("wb") as out, (output / "build.log").open("wb") as err:
        subprocess.run(COMMAND, cwd=folder, env=env, stdout=out, stderr=err, check=True)
    return artifacts(output, str(folder))


def artifacts(output, source):
    executable = None
    features = {}
    root = Path(source)
    libs = {
        "ironhorse_vm": ("rust/engine/ironhorse-vm", "0.0.2"),
        "ironhorse_snapshot": ("rust/engine/ironhorse-snapshot", "0.0.2"),
        "ironhorse_store_sqlite": ("rust/endo/ironhorse-store-sqlite", "0.1.0"),
        "endo": ("rust/endo", "0.1.0"),
    }
    entries = [json.loads(line) for line in (output / "build.jsonl").read_text().splitlines()]
    require(entries and entries[-1] == {"reason": "build-finished", "success": True},
            "build did not succeed")
    for entry in entries:
        if entry.get("reason") != "compiler-artifact":
            continue
        target = entry["target"]
        name = target["name"]
        if name not in libs and name != TARGET:
            continue
        crate, version = libs["endo" if name == TARGET else name]
        source_file = f"tests/{name}.rs" if name == TARGET else "src/lib.rs"
        profile = entry["profile"]
        require(name not in features and target["kind"] == (["test"] if name == TARGET else ["lib"])
                and Path(target["src_path"]) == root / crate / source_file
                and entry["package_id"] == f"path+{(root / crate).as_uri()}#{version}"
                and profile["opt_level"] == "3" and profile["debug_assertions"] is False
                and profile["overflow_checks"] is True and profile["test"] is (name == TARGET),
                f"incorrect release artifact for {name}")
        features[name] = sorted(entry["features"])
        if name == TARGET:
            executable = Path(entry["executable"])
    require(features.keys() == libs.keys() | {TARGET} and features["endo"] == features[TARGET]
            and "consensus" in features["ironhorse_vm"]
            and "native-view-harden" in features["ironhorse_vm"]
            and "native-delivery" in features["endo"]
            and "publication-test-hooks" not in features["ironhorse_store_sqlite"]
            and "publication-test-hooks" not in features["endo"],
            "unexpected release features")
    return executable, features


def run_probe(folder, output, env):
    output.mkdir()
    built, features = build(folder, output, env)
    executable = output / TARGET
    shutil.copy2(built, executable)
    binary = digest(executable)
    with (output / "raw.log").open("wb") as out:
        subprocess.run([executable, *TEST], cwd=folder, env=env, stdout=out,
                       stderr=subprocess.STDOUT, check=True)
    require(binary == digest(executable), "binary changed while measuring")
    return {"features": features, "binary": binary, "source": str(folder),
            "raw": digest(output / "raw.log"), "cargo": digest(output / "build.jsonl"),
            "diagnostics": digest(output / "build.log")}


def rows(raw, prefix):
    return [json.loads(line.removeprefix(prefix)) for line in raw.splitlines()
            if line.startswith(prefix)]


def decode(raw):
    require(re.findall(r"^running (\d+) tests?$", raw, re.M) == ["1"] and
            re.findall(r"^test (.+?) \.\.\. (.+)$", raw, re.M) == [("reference_wake_matrix", "ok")] and
            re.findall(r"^test result: (.+)$", raw, re.M) and
            len(re.findall(r"^test result:", raw, re.M)) == 1 and
            re.search(r"^test result: ok\. 1 passed; 0 failed; 0 ignored;", raw, re.M),
            "expected one passing release matrix")
    workflow.require_reference_matrix(raw)
    return rows(raw, "M4R1 ")


def verify_logs(folder, manifest, *, archived=False):
    results = []
    for mode in ("normal", "observer"):
        item = manifest[mode]
        arm = folder / mode
        require(digest(arm / "build.jsonl") == item["cargo"] and
                digest(arm / "build.log") == item["diagnostics"], f"{mode}: build logs changed")
        _, features = artifacts(arm, item["source"])
        require(features == item["features"] and re.fullmatch("[0-9a-f]{64}", item["binary"]),
                f"{mode}: invalid build metadata")
        if not archived:
            require(digest(arm / TARGET) == item["binary"], f"{mode}: binary changed")
        log = arm / "raw.log"
        require(digest(log) == manifest[mode]["raw"], f"changed {mode} output")
        results.append(log.read_text())
    require(manifest["normal"]["features"] == manifest["observer"]["features"],
            "observed features changed")
    require(manifest["normal"]["binary"] != manifest["observer"]["binary"],
            "instrumented build identical to control")
    normal, observer = results
    require("START1 " not in normal and "LINEAGE1 " not in normal, "trace in control build")
    original = decode(normal)
    observed = decode(observer)
    traces = rows(observer, "START1 ")
    summary = check.check(original, observed, traces)
    key = lambda row: (row["size"], row["case"])
    lineage = rows(observer, "LINEAGE1 ")
    require(len(lineage) == 16 and {key(r) for r in lineage} == check.KEYS,
            "incomplete seed lineage")
    for size in (1024, 1_000_000):
        seeds = {r["sha256"] for r in lineage if r["size"] == size and r["case"] != "alias"}
        alias = next(r["sha256"] for r in lineage if key(r) == (size, "alias"))
        require(len(seeds) == 1 and alias not in seeds and
                all(re.fullmatch("[0-9a-f]{64}", h) for h in seeds | {alias}), "wrong seed lineage")
    for trace in traces:
        start = int(trace["case"] == "alias")
        profile = trace["profile"]
        require(type(trace["before"]) is int and type(trace["after"]) is int
                and trace["before"] == start and trace["after"] == start + 1
                and type(profile) is list and len(profile) == 32
                and all(type(b) is int and 0 <= b <= 255 for b in profile)
                and type(trace["recorderBytes"]) is int and trace["recorderBytes"] > 0
                and isinstance(trace["sqlite"], str)
                and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", trace["sqlite"]),
                "missing observer context")
    for size in (1024, 1_000_000):
        require(len({bytes(r["profile"]) for r in traces if r["size"] == size}) == 1,
                "profile changed across probes")
    summary["context"] = [{k: v for k, v in trace.items() if k != "events"} for trace in traces]
    summary["lineage"] = lineage
    return summary


def write(path, value):
    path.write_text(json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n")


def run(folder):
    info = identity()
    folder.mkdir(exist_ok=False)
    root = folder / "source"
    prepare(root)
    env = os.environ.copy()
    for name in tuple(env):
        if name.startswith("IH_M4R_"):
            del env[name]
    env.update(CARGO_TARGET_DIR=str(folder / "target"), CARGO_NET_OFFLINE="true",
               RUST_MIN_STACK="33554432")
    info["normal"] = run_probe(root, folder / "normal", env)
    subprocess.run(["git", "apply", "--whitespace=error", str(HERE / "observer.patch")],
                   cwd=root, check=True)
    info["observer"] = run_probe(root, folder / "observer", env)
    require(identity() == {k: v for k, v in info.items() if k not in ("normal", "observer")},
            "inputs changed during measurement")
    write(folder / "manifest.json", info)
    write(folder / "summary.json", verify_logs(folder, info))


def verify(folder, *, archived=False):
    validate_packet()
    info = json.loads((folder / "manifest.json").read_text())
    for name in ("run.py", "check.py", "packet.sha256", "observer.patch"):
        require(info["inputs"][name] == digest(HERE / name), f"{name} changed")
    require(info["base"] == BASE and info["build"] == COMMAND and info["test"] == TEST,
            "source or command changed")
    require(info["verifier"] == digest(NATIVE / "workflow.py"), "matrix verifier changed")
    if not archived:
        now = identity()
        require(all(info[k] == v for k, v in now.items()), "build environment changed")
    summary = verify_logs(folder, info, archived=archived)
    require(json.loads(json.dumps(summary)) == json.loads((folder / "summary.json").read_text()),
            "phase summary changed")
    print("Reconciled 16 release traces at two scales")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("run", "verify", "audit-archive"))
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    directory = args.directory.resolve()
    if args.action == "run":
        run(directory)
    verify(directory, archived=args.action == "audit-archive")
