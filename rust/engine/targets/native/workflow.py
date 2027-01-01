#!/usr/bin/env python3
"""Audit native IronHorse ownership and record exact control observations."""

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
from pathlib import Path

import recovery

ROOT = Path(__file__).resolve().parents[4]
NATIVE = Path(__file__).resolve().parent
ENGINE = ROOT / "rust/engine"
SQLITE = "rust/endo/ironhorse-store-sqlite"
VM = "rust/engine/ironhorse-vm"
SNAPSHOT = "rust/engine/ironhorse-snapshot"
MODES = ("smoke", "pilot", "primitives")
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
    """An inventory or evidence check failed."""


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


def audit_primitive_witness(name, witness):
    vm_cases = {
        "script-and-jobs": "throw_drains_fifo_and_current_view_bytes_are_copied",
        "one-fuel-allowance": "fuel_counts_script_and_jobs_with_a_final_settled_check",
        "valid-and-empty-output": "empty_views_consume_record_quota_and_invalid_views_do_not",
        "invalid-output-views": "outbound_validation_rejects_shared_detached_and_out_of_bounds_views",
        "bounded-copy": "byte_quota_and_fuel_both_refuse_before_copy",
        "operational-stop": "operational_stop_discards_staged_outputs",
        "slot-quota": "slot_exhaustion_uses_the_slot_limit_and_bypasses_guest_handlers",
        "admission-refusal": "input_admission_and_operational_stops_leave_the_machine_untouched",
    }
    targets = {
        **{label: (VM, "native_delivery", case) for label, case in vm_cases.items()},
        "in-flight-cut": (VM, "ironhorse_vm",
                          "interp::delivery::checkpoint_boundary::"
                          "delivery_refuses_checkpoint_at_each_in_flight_boundary"),
        "memory-checkpoint": (SNAPSHOT, "store_checkpoint", "store_tracks_live_machine_memory"),
        "sqlite-checkpoint": (SQLITE, "store_suite", "sqlite_on_disk_checkpoint_acceptance"),
        "incompatible-meter": (SNAPSHOT, "state_golden",
                               "other_meter_schedule_refuses_container_and_resident_store"),
        "sqlite-commit-failure": (SQLITE, "ironhorse_store_sqlite",
                                  "tests::sql_abort_after_row_mutation_rolls_back"),
        "memory-rollback": (SNAPSHOT, "native_delivery_checkpoint",
                            "failed_delivery_requires_checkpoint_restore"),
        "sqlite-rollback": (SQLITE, "native_delivery_checkpoint",
                            "failed_delivery_requires_checkpoint_restore"),
    }
    crate, suite, case = targets[name]
    source = {
        "in-flight-cut": f"{VM}/src/interp/delivery_checkpoint_boundary.rs",
        "sqlite-commit-failure": f"{SQLITE}/src/lib.rs",
    }.get(name, f"{crate}/tests/{suite}.rs")
    workspace = "." if crate == SQLITE else "rust/engine"
    prefix = "" if workspace == "." else f"{workspace}/"
    lib = name in {"in-flight-cut", "sqlite-commit-failure"}
    require(
        witness["package"] == Path(crate).name and witness["suite"] == suite
        and witness["case"] == case and witness["source"] == source
        and witness["manifest"] == f"{prefix}Cargo.toml"
        and witness["lock"] == f"{prefix}Cargo.lock"
        and witness.get("cwd", ".") == workspace
        and witness.get("kind", "test") == ("lib" if lib else "test")
        and witness.get("target_source", source) == (f"{crate}/src/lib.rs" if lib else source)
        and witness["features"] == ["consensus" if crate == VM else "ironhorse-vm/consensus"]
        and witness.get("release") is True and not witness.get("ignored"),
        f"{name}: primitive witness configuration changed",
    )


def witness_paths(witness):
    return {witness["source"], witness.get("target_source", witness["source"]),
            *witness.get("helpers", [])}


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
        "primitives": {
            "IH-NATIVE-INPUT-1": ["script-and-jobs", "one-fuel-allowance", "in-flight-cut"],
            "IH-NATIVE-OUTPUT-1": ["script-and-jobs", "valid-and-empty-output",
                                   "invalid-output-views", "bounded-copy", "operational-stop"],
            "IH-NATIVE-OUTCOME-1": ["script-and-jobs", "bounded-copy", "operational-stop",
                                    "slot-quota", "admission-refusal"],
            "IH-NATIVE-CHECKPOINT-1": ["in-flight-cut", "memory-checkpoint", "sqlite-checkpoint",
                                       "sqlite-commit-failure", "sqlite-rollback", "incompatible-meter"],
            "IH-NATIVE-ROLLBACK-1": ["memory-rollback", "sqlite-rollback"],
        },
    }
    for mode, mappings in expected.items():
        names = {name for witnesses in mappings.values() for name in witnesses}
        require({req: obligation[mode] for req, obligation in requirements.items()
                 if mode in obligation} == mappings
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
    for mode in MODES:
        for name, witness in recipe[mode].items():
            if mode == "primitives":
                audit_primitive_witness(name, witness)
            require(not any("native-view-harden" in feature for feature in witness["features"]),
                    f"{name}: the U1 schedule is selected by the ordinary build")
            for path in witness_paths(witness) | {witness["manifest"], witness["lock"]}:
                require((ROOT / path).is_file(), f"{name}: missing witness input {path}")
            source = (ROOT / witness["source"]).read_text()
            case = witness["case"].split("::")[-1]
            require(re.search(rf"\bfn\s+{re.escape(case)}\s*\(", source),
                    f"{name}: named {mode} test missing from source")


def native_recipe():
    hardening = read_json(NATIVE / "recipes/uint8array-harden.json")
    primitives = read_json(NATIVE / "recipes/native-primitives.json")
    require(primitives["state"] == hardening["state"] == "provisional",
            "this gate has only provisional evidence")
    require(not hardening["requirements"].keys() & primitives["requirements"].keys(),
            "overlapping hardening and primitive requirements")
    return {
        **hardening,
        "requirements": hardening["requirements"] | primitives["requirements"],
        "primitives": primitives["primitives"],
    }


def load():
    inventory = read_json(NATIVE / "ownership.json")
    recipe = native_recipe()
    audit_inventory(inventory, current_sources())
    audit_recipe(recipe, inventory["owned_paths"])
    recovery.audit(recovery.load())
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
    vm_features = set()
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
        if item.get("manifest_path") == str(ROOT / VM / "Cargo.toml"):
            vm_features.update(item["features"])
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
    if {"consensus", "ironhorse-vm/consensus"}.intersection(witness["features"]):
        require({"consensus", "deterministic-math"} <= vm_features
                and "native-view-harden" not in vm_features,
                f"{case}: Cargo did not build the native consensus profile")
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
        "rust/engine/targets/native", "rust/engine/targets/rust", "rust/engine/workflow",
        ".github/workflows/ironhorse-spec.yml",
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
    require(inputs == fingerprint(output), f"inputs changed during {mode} run")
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
    worker = recovery.load()
    holes = json.loads(command([str(ENGINE / "spec/specgraph"), "holes", "--all", "--json"]))
    owned = {path: dict(mapping) for path, mapping in inventory["owned_paths"].items()}
    requirements = dict(recipe["requirements"])
    links = worker["requirements"] | worker["callers"]
    for req, groups in links.items():
        gaps = [hole["file"] for hole in holes["holes"]
                if hole["status"] == "open" and req in hole["about"]]
        node = "checkpoint-policy" if req in worker["callers"] else worker["node"]
        requirements[req] = {"node": node, "pending": ", ".join(gaps)}
        for path in groups["sources"] | groups.get("bundles", {}):
            entry = owned.setdefault(path, {"owner": "worker integration", "requirements": []})
            entry["requirements"] = [*entry["requirements"], req]
    cited = {req for req, groups in links.items() if query in groups["checks"]} | {
        req for req, obligation in requirements.items()
        for mode in MODES for name in obligation.get(mode, [])
        if query in witness_paths(recipe[mode][name])
    }
    if query in requirements:
        direct = {query}
    elif query in owned or cited:
        direct = set(owned.get(query, {}).get("requirements", [])) | cited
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
            f"specification graph did not resolve recipe requirement: {req}",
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
                    for name in requirements[req].get("smoke", [])
                },
                "pilot_witness": {
                    name: {"cwd": recipe["pilot"][name].get("cwd", "."),
                           "command": cargo_test(recipe["pilot"][name])}
                    for name in requirements[req].get("pilot", [])
                },
                "primitive_witness": {
                    name: {"cwd": recipe["primitives"][name].get("cwd", "."),
                           "command": cargo_test(recipe["primitives"][name]),
                           "paths": sorted(witness_paths(recipe["primitives"][name]))}
                    for name in requirements[req].get("primitives", [])
                },
                **({"worker_recovery": links[req],
                    "command": "rust/engine/spec/specgraph worker-check"}
                   if req in links else {}),
                "pending_witness": requirements[req]["pending"],
            }
            for req in sorted(affected)
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("audit")
    commands.add_parser("worker-check")
    commands.add_parser("impact").add_argument("query")
    for action in ("run", "verify"):
        observation = commands.add_parser(action)
        observation.add_argument("output", type=Path)
        modes = observation.add_mutually_exclusive_group()
        modes.add_argument("--pilot", dest="mode", action="store_const", const="pilot")
        modes.add_argument("--primitives", dest="mode", action="store_const", const="primitives")
        observation.set_defaults(mode="smoke")
    args = parser.parse_args()
    try:
        inventory, recipe = load()
        if args.action == "audit":
            print(f"Audited {len(inventory['owned_paths'])} owned and "
                  f"{len(inventory['inherited_unmapped'])} inherited production paths")
        elif args.action == "worker-check":
            recovery.check()
        elif args.action == "impact":
            print(json.dumps(impact(args.query, inventory, recipe), indent=2, sort_keys=True))
        elif args.action == "run":
            run(args.output.resolve(), recipe, args.mode)
        elif args.action == "verify":
            verify(args.output.resolve(), recipe, args.mode)
    except (GateError, OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
