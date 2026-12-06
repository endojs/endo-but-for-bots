#!/usr/bin/env python3
"""Inventory, inherited smoke and pilot observations for native IronHorse."""

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
NATIVE = Path(__file__).resolve().parent
ENGINE = ROOT / "rust/engine"
SQLITE = "rust/endo/ironhorse-store-sqlite"
BASELINE = "372e6adc087e4ca66700caa6380001a5b6cffc73"
BASELINE_DIGEST = "6ff509358607a6d25030945c459e03c2af42d07dfbd4b38e6e5e08e1f50c452f"
BUILD_INPUTS = {
    ".gitmodules",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust/engine/Cargo.toml",
    "rust/engine/Cargo.lock",
    "rust/engine/rust-toolchain.toml",
}
CRATE_INPUTS = {"Cargo.toml", "build.rs", "src", "csrc"}


class GateError(Exception):
    """An inventory or smoke control failed."""


def require(condition, message):
    if not condition:
        raise GateError(message)


def command(args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def read_json(path):
    return json.loads(path.read_text())


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def current_sources():
    """Scan source directories directly, including source ignored by Git."""
    paths = set()
    crates = [
        path for path in ENGINE.iterdir()
        if path.name.startswith("ironhorse-") or path.name == "xs-oracle"
    ]
    crates.append(ROOT / SQLITE)
    candidates = [ROOT / name for name in BUILD_INPUTS]
    for crate in crates:
        require(crate.is_dir() and not crate.is_symlink(), f"invalid crate directory: {crate}")
        for name in CRATE_INPUTS:
            path = crate / name
            if path.is_dir() and not path.is_symlink():
                candidates.extend(path.rglob("*"))
            else:
                candidates.append(path)
    for path in candidates:
        if path.exists() or path.is_symlink():
            require(not path.is_symlink(), f"symlink in production inventory: {path}")
            if path.is_file():
                paths.add(path.relative_to(ROOT).as_posix())
    return paths


def audit_inventory(inventory, current):
    owned = inventory["owned_paths"]
    inherited = inventory["inherited_unmapped"]
    require(inventory["baseline"] == BASELINE, "ownership inventory changed baseline")
    require(not owned.keys() & inherited.keys(), "a production path is mapped and inherited")
    baseline = dict(inherited)
    baseline.update({
        path: mapping["baseline_blob"] for path, mapping in owned.items()
        if mapping.get("baseline_blob") is not None
    })
    baseline_digest = hashlib.sha256(json.dumps(baseline, sort_keys=True).encode()).hexdigest()
    require(baseline_digest == BASELINE_DIGEST, "stale or narrowed baseline inventory")
    missing = sorted(baseline.keys() - current)
    require(not missing, f"baseline production paths missing: {missing}")
    declared = owned.keys() | inherited.keys()
    require(declared == current, f"unowned paths: {sorted(current - declared)}; "
            f"stale entries: {sorted(declared - current)}")
    changed = []
    for path, blob in inherited.items():
        source = ROOT / path
        payload = source.read_bytes()
        git_blob = hashlib.sha1(f"blob {len(payload)}\0".encode() + payload).hexdigest()
        if blob != git_blob or source.stat().st_mode & 0o111:
            changed.append(path)
    require(not changed, f"changed unmapped production paths: {changed}")


def audit_recipe(recipe, owned):
    requirements = recipe["requirements"]
    require(recipe["state"] == "provisional", "this gate has only provisional evidence")
    expected = {
        "smoke": {
            "IH-U8H-SEM-1": ["native-semantics"],
            "IH-U8H-WORK-1": [],
            "IH-U8H-RESUME-1": ["sqlite-lifecycle"],
        },
        "pilot": {
            "IH-U8H-SEM-1": ["sqlite-small", "sqlite-large"],
            "IH-U8H-WORK-1": ["vm-work", "sqlite-small", "sqlite-large"],
            "IH-U8H-RESUME-1": ["sqlite-small", "sqlite-large"],
        },
    }
    for mode, mappings in expected.items():
        names = {name for witnesses in mappings.values() for name in witnesses}
        require({req: obligation[mode] for req, obligation in requirements.items()} == mappings
                and recipe[mode].keys() == names,
                f"required {'inherited ' if mode == 'smoke' else ''}{mode} "
                "controls missing or mapped differently")
    for path, mapping in owned.items():
        ids = mapping["requirements"]
        require(mapping["owner"] and ids and set(ids) <= requirements.keys(),
                f"invalid owner or recipe mapping: {path}")
    covered = {item for mapping in owned.values() for item in mapping["requirements"]}
    require(covered == requirements.keys(), "requirements and ownership mapping disagree")
    for req, obligation in requirements.items():
        node = obligation["node"]
        document = (ENGINE / "spec/nodes" / f"{node}.md").read_text()
        require(re.search(rf"\b{re.escape(req)}\b", document),
                f"requirement missing from graph node: {req}")
        require(obligation["pending"], f"pending witness missing: {req}")
    for name, witness in (recipe["smoke"] | recipe["pilot"]).items():
        for field in ("manifest", "lock", "source"):
            require((ROOT / witness[field]).is_file(), f"{name}: missing {field}")
        for path in witness.get("helpers", []):
            require((ROOT / path).is_file(), f"{name}: missing helper {path}")
        source = (ROOT / witness["source"]).read_text()
        case = witness["case"].split("::")[-1]
        require(re.search(rf"\bfn\s+{re.escape(case)}\s*\(", source),
                f"{name}: named {'pilot' if name in recipe['pilot'] else 'smoke'} "
                "test missing from source")


def load():
    inventory = read_json(NATIVE / "ownership.json")
    recipe = read_json(NATIVE / "recipes/uint8array-harden.json")
    audit_inventory(inventory, current_sources())
    audit_recipe(recipe, inventory["owned_paths"])
    return inventory, recipe


def cargo_test(witness):
    cwd = Path(witness.get("cwd", "."))
    manifest = Path(witness["manifest"]).relative_to(cwd)
    args = [
        "cargo", "test", "--locked", "--manifest-path", str(manifest),
        "--color", "never", "--message-format=json", "-p", witness["package"],
    ]
    if witness.get("release"):
        args.append("--release")
    if witness["features"]:
        args.extend(["--features", ",".join(witness["features"])])
    if witness.get("kind") == "lib":
        args.append("--lib")
    else:
        args.extend(["--test", witness["suite"]])
    args.extend([witness["case"], "--", "--exact"])
    if witness.get("ignored"):
        args.extend(["--ignored", "--show-output"])
    return args


def verdict(witness, output, status):
    case = witness["case"]
    require(status == 0, f"{case}: Cargo exited {status}")
    require(re.findall(r"^running (\d+) tests?$", output, re.MULTILINE) == ["1"],
            f"{case}: expected exactly one test to run")
    require(re.findall(r"^test (.+?) \.\.\. (.+)$", output, re.MULTILINE) == [(case, "ok")],
            f"{case}: exact passing test verdict missing")
    require(re.search(r"^test result: ok\. 1 passed; 0 failed; 0 ignored;", output, re.MULTILINE),
            f"{case}: unexpected test summary")

    artifacts = []
    features = {}
    kind = witness.get("kind", "test")
    target_source = witness.get("target_source", witness["source"])
    for line in output.splitlines():
        if not line.startswith("{"):
            continue
        item = json.loads(line)
        if item.get("reason") != "compiler-artifact":
            continue
        package = item["package_id"]
        features.setdefault(package, set()).add(tuple(item["features"]))
        target = item["target"]
        if (
            item["executable"]
            and target["kind"] == [kind]
            and item["profile"]["test"]
            and target["name"] == witness["suite"]
            and Path(target["src_path"]).resolve() == ROOT / target_source
        ):
            artifacts.append(Path(item["executable"]))
    require(len(artifacts) == 1, f"{case}: exact Cargo test artifact missing or ambiguous")
    executable = artifacts[0]
    require(executable.is_file(), f"{case}: Cargo test executable missing: {executable}")
    return {
        "case": case,
        "result": "ok",
        "executable": str(executable),
        "executable_sha256": digest(executable),
        "cargo_artifact_features": {key: sorted(value) for key, value in features.items()},
    }


def tracked_inputs():
    inputs = command([
        "git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--",
        *sorted(BUILD_INPUTS), ".cargo", "rust/engine/.cargo", "rust/engine/spec",
        "rust/engine/targets/native", "rust/engine/targets/rust",
        ":(glob)rust/engine/ironhorse-*/tests/**", "rust/engine/xs-oracle/tests", SQLITE,
    ])
    return {path for path in inputs.rstrip("\0").split("\0")
            if "__pycache__" not in Path(path).parts
            and not path.startswith("rust/engine/targets/native/evidence/")}


def fingerprint(output):
    paths = current_sources() | tracked_inputs()
    require(not any((ROOT / path).is_relative_to(output) for path in paths),
            "observation directory overlaps an input path")
    files = {}
    for path in sorted(paths):
        source = ROOT / path
        require(source.is_file() and not source.is_symlink(), f"input missing: {path}")
        files[path] = digest(source)
    submodule = command(["git", "submodule", "status", "--recursive"])
    require(not any(line.startswith(("+", "-", "U")) for line in submodule.splitlines()),
            f"initialize pinned submodules first: {submodule}")
    require(not command(["git", "status", "--porcelain", "--untracked-files=normal"],
                        cwd=ROOT / "c/moddable"), "Moddable submodule has local changes")
    return {
        "head": command(["git", "rev-parse", "HEAD"]),
        "submodules": submodule,
        "cargo": command(["cargo", "-vV"]),
        "rustc": command(["rustc", "-vV"]),
        "platform": platform.platform(),
        "build_environment": {
            name: os.environ[name] for name in [
                "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET", "CARGO_INCREMENTAL",
                "RUST_MIN_STACK", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                "RUSTUP_TOOLCHAIN", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
            ] if name in os.environ
        },
        "files": files,
    }


def run(output, recipe, mode="smoke"):
    require(not output.is_relative_to(ROOT), "place observations outside the repository")
    inputs = fingerprint(output)
    output.mkdir()
    observations = {}
    for name, witness in recipe[mode].items():
        args = cargo_test(witness)
        cwd = witness.get("cwd", ".")
        print(f"Running {mode} witness {name}", flush=True)
        process = subprocess.run(args, cwd=ROOT / cwd, stdout=subprocess.PIPE,
                                 stderr=subprocess.STDOUT, check=False)
        log = output / f"{name}.log"
        log.write_bytes(process.stdout)
        observation = verdict(witness, log.read_text(errors="replace"), process.returncode)
        observations[name] = {
            **observation, "command": args, "cwd": cwd, "exit": process.returncode,
            "log_sha256": digest(log),
        }
    require(inputs == fingerprint(output), "inputs changed during smoke run")
    write_json(output / "observation.json", {"inputs": inputs, mode: observations})
    print(f"Recorded {len(observations)} {mode} verdicts in {output}")


def verify(output, recipe, mode="smoke"):
    record = read_json(output / "observation.json")
    require(record["inputs"] == fingerprint(output), "observation inputs changed")
    require(record.get(mode, {}).keys() == recipe[mode].keys(), f"{mode} verdicts missing or extra")
    for name, observation in record[mode].items():
        witness = recipe[mode][name]
        log = output / f"{name}.log"
        require(observation["log_sha256"] == digest(log), f"{name}: log digest changed")
        replayed = {
            **verdict(witness, log.read_text(errors="replace"), observation["exit"]),
            "command": cargo_test(witness), "cwd": witness.get("cwd", "."),
            "exit": observation["exit"],
            "log_sha256": digest(log),
        }
        # JSON normalizes tuples in Cargo feature sets.
        require(observation == json.loads(json.dumps(replayed)), f"{name}: observation changed")
    print(f"Verified {len(record[mode])} {mode} verdicts")


def impact(query, inventory, recipe):
    owned = inventory["owned_paths"]
    requirements = recipe["requirements"]
    if query in requirements:
        direct = {query}
    elif query in owned:
        direct = set(owned[query]["requirements"])
    elif query in inventory["inherited_unmapped"]:
        raise GateError(f"inherited production path has no mapped witness: {query}")
    else:
        raise GateError(f"unknown requirement or production path: {query}")

    affected = set(direct)
    for req in sorted(direct):
        graph = json.loads(command([str(ENGINE / "spec/specgraph"), "impact", req, "--json"]))
        require(
            any(unit["id"] == requirements[req]["node"] and
                any(entry["id"] == req for entry in unit["requirements"])
                for unit in graph["units"]),
            f"pinned graph did not resolve recipe requirement: {req}",
        )
        dependent_nodes = {entry["id"] for entry in graph["dependents"]}
        affected.update(
            candidate for candidate, obligation in requirements.items()
            if obligation["node"] in dependent_nodes
        )

    return {
        "query": query,
        "direct": sorted(direct),
        "dependent": sorted(affected - direct),
        "requirements": {
            req: {
                "owned_paths": {
                    path: mapping["owner"] for path, mapping in owned.items()
                    if req in mapping["requirements"]
                },
                "inherited_smoke": {
                    name: cargo_test(recipe["smoke"][name])
                    for name in requirements[req]["smoke"]
                },
                "pilot_witness": {
                    name: {"cwd": recipe["pilot"][name].get("cwd", "."),
                           "command": cargo_test(recipe["pilot"][name])}
                    for name in requirements[req]["pilot"]
                },
                "pending_witness": requirements[req]["pending"],
            }
            for req in sorted(affected)
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("audit")
    commands.add_parser("impact").add_argument("query")
    for action in ("run", "verify"):
        observation = commands.add_parser(action)
        observation.add_argument("output", type=Path)
        observation.add_argument("--pilot", action="store_true")
    args = parser.parse_args()
    try:
        inventory, recipe = load()
        if args.action == "audit":
            print(f"Audited {len(inventory['owned_paths'])} owned and "
                  f"{len(inventory['inherited_unmapped'])} inherited production paths")
        elif args.action == "impact":
            print(json.dumps(impact(args.query, inventory, recipe), indent=2, sort_keys=True))
        elif args.action == "run":
            run(args.output.resolve(), recipe, "pilot" if args.pilot else "smoke")
        elif args.action == "verify":
            verify(args.output.resolve(), recipe, "pilot" if args.pilot else "smoke")
    except (GateError, OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
