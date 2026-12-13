"""Trace the retained Rust worker and host across the SQLite publication boundary."""

import hashlib
import json
import os
import re
import subprocess
from pathlib import Path

NATIVE = Path(__file__).resolve().parent
ROOT = NATIVE.parents[3]
WORKER = "rust/thixotrope-ironhorse-worker"
PACKAGE = ["corepack", "yarn", "workspace", "@endo/thixotrope"]
BUNDLES = {"packages/thixotrope/dist-ironhorse/" + name for name in ("boot.js", "worker-peer.js")}


def load():
    return json.loads((NATIVE / "recipes/worker-recovery.json").read_text())


def audit(recipe, built=False):
    """Check unique anchors, both bundle outputs and coverage of all Rust worker sources."""
    node = (NATIVE.parents[1] / "spec/nodes/worker-checkpoint-recovery.md").read_text()
    ids = set(re.findall(r"^- \*\*(IH-RECOVERY-[A-Z]+-1)\*\*", node, re.MULTILINE))
    if (recipe["node"] != "worker-checkpoint-recovery" or not ids
            or ids != recipe["requirements"].keys()):
        raise ValueError("recovery requirement inventory disagrees with graph")
    sources, bundles = set(), set()
    for req, groups in recipe["requirements"].items():
        if not groups.get("sources") or not groups.get("checks"):
            raise ValueError(f"{req} needs source and witness mappings")
        if req in ("IH-RECOVERY-BOOT-1", "IH-RECOVERY-EFFECT-1"):
            if set(groups.get("bundles", {})) != BUNDLES:
                raise ValueError(f"{req}: incorrect boot bundles")
        sources.update(groups["sources"])
        bundles.update(groups.get("bundles", {}))
        for kind, paths in groups.items():
            if kind == "bundles" and not built:
                continue
            for path, anchor in paths.items():
                source = ROOT / path
                if (not anchor or source.is_symlink() or not source.is_file()
                        or source.read_text().count(anchor) != 1):
                    raise ValueError(f"{req}: expected one {kind} anchor {anchor!r} in {path}")
    worker = {str(p.relative_to(ROOT)) for p in (ROOT / WORKER / "src").rglob("*.rs")}
    worker.add(WORKER + "/Cargo.toml")
    if worker - sources or bundles != BUNDLES:
        raise ValueError(f"unmapped worker sources {worker - sources} or incorrect boot bundles")


def check():
    """Run the real worker and both boot bundles, rejecting filtered-out checks."""
    # Always execute the artifacts built here, even in a shell configured for
    # a different worker, bundle directory or Cargo output directory.
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target"))
    env.pop("THIXOTROPE_IRONHORSE_WORKER", None)
    env.pop("THIXOTROPE_BOOT_DIR", None)
    recipe = load()
    audit(recipe)
    crate = "thixotrope-ironhorse-worker"
    cargo = ["cargo", "build", "--locked", "--release", "-p", crate]
    subprocess.run(cargo, cwd=ROOT, env=env, check=True)
    subprocess.run([*PACKAGE, "build:ironhorse-bundles"], cwd=ROOT, env=env, check=True)
    audit(recipe, built=True)
    inputs = {path for groups in recipe["requirements"].values()
              for paths in groups.values() for path in paths}
    inputs.update(["Cargo.toml", "Cargo.lock", "yarn.lock", "rust-toolchain.toml",
                   "rust/engine/targets/native/recipes/worker-recovery.json",
                   "rust/engine/spec/nodes/worker-checkpoint-recovery.md",
                   "packages/thixotrope/ava.ironhorse.config.mjs"])
    binary = ROOT / "target/release" / crate

    def hashes():
        return {path: hashlib.sha256((ROOT / path).read_bytes()).hexdigest()
                for path in sorted(inputs | {str(binary.relative_to(ROOT))})}

    before = hashes()
    rust = subprocess.check_output(["cargo", "test", *cargo[2:]], cwd=ROOT, env=env, text=True)
    print(rust, flush=True)
    for groups in recipe["requirements"].values():
        for source, anchor in groups["checks"].items():
            if source.endswith(".rs"):
                name = anchor.removeprefix("fn ").removesuffix("(")
                if not re.search(rf"^test (?:tests::)?{re.escape(name)} \.\.\. ok$", rust, re.M):
                    raise ValueError(f"missing Rust verdict: {name}")
    # Match TAP verdicts, independent of the test order or AVA's file prefixes.
    cases = [
        "runtime is pinned during use and incompatible restart preserves stored state",
        "acknowledged mutations survive crash replay without duplication",
        "a failed intent write leaves the journal recoverable",
        *[f"native delivery includes cleanup frames and restores ({kind})"
          for kind in ("combined", "legacy handshake")],
        *[f"SIGKILL recovery at {phase} preserves exactly one increment"
          for phase in ("journal", "heap", "output", "snapshot")],
        *[f"repeated SIGKILL recovery at {phase} selects the matching heap token"
          for phase in ("checkpoint-intent", "checkpoint-commit")],
    ]
    tap = subprocess.run([*PACKAGE, "test:ironhorse", "--tap",
                          "test/ironhorse/delivery.js", "test/ironhorse/reliability.js",
                          "test/ironhorse/scenarios.js", *["--match=" + case for case in cases]],
                         cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE)
    print(tap.stdout, flush=True)
    tap.check_returncode()
    verify_tap(tap.stdout, cases)
    transport = subprocess.run(
        [*PACKAGE, "test", "--tap", "test/incremental-checkpoint-transport.test.js"],
        cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE)
    print(transport.stdout, flush=True)
    transport.check_returncode()
    verify_transport(transport.stdout)
    after = hashes()
    changed = [path for path in before if before[path] != after[path]]
    if changed:
        raise ValueError(f"worker inputs or artifacts changed during the run: {changed}")
    print(json.dumps({"worker": before, "passed": cases}, indent=2))


def verify_transport(output):
    cases = [
        "incremental cadence advances the cut with the same incarnation",
        "closing the transport leaves the journal for in-flight output it dropped",
        "the first snapshot publishes only after success",
        "restart before commit selects the matching cut before replay",
        "restart after commit selects the matching cut before replay",
        "uncertain metadata publication waits for exit before reopening",
        "a failed intent write never asks the worker to commit",
        "an unknown checkpoint token fails closed before replay",
    ]
    reports = re.split(r"^TAP version 13$", output, flags=re.M)[1:]
    if len(reports) != 3:
        raise ValueError("expected a TAP report for each of the three SES configurations")
    for report in reports:
        verify_tap(report, cases)


def verify_tap(output, cases):
    for case in cases:
        matches = re.findall(rf"^ok \d+ - (?:.* › )?{re.escape(case)}$", output, re.M)
        if len(matches) != 1:
            raise ValueError(f"expected one passing integration verdict: {case}")
