#!/usr/bin/env python3
"""Audit the native IronHorse inventory and record provisional observations."""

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
VM = "rust/engine/ironhorse-vm"
DELIVERY_TEST = "rust/endo/tests/ironhorse_delivery.rs"
DELIVERY_GENERATED = {
    f"rust/endo/xsnap/src/{name}.js" for name in (
        "ses_boot", "worker_bootstrap", "archive_text_endowments", "daemon_bootstrap",
    )
}
DELIVERY_CASES = {
    "ironhorse_delivery::tests::changed_charging_points_refuse_restore_with_identical_weights",
    "native_relink_slot_refusal_is_admission_before_guest_execution",
    "slot_exhaustion_uses_the_slot_limit_and_bypasses_guest_handlers",
    "a_throw_from_a_jobs_custom_capability_does_not_stop_later_jobs",
    "byte_quota_and_fuel_both_refuse_before_copy",
    "fuel_interrupts_regexp_work_before_the_match_completes",
    "input_admission_and_operational_stops_leave_the_machine_untouched",
    "interp::delivery::tests::provisional_credit_settles_once_before_comparing_whole_fuel",
    "interp::delivery::tests::unrepresentable_delivery_debit_keeps_the_last_settled_total",
    "ironhorse_delivery::tests::replay_detects_a_changed_receipt_or_effect",
    "legacy_credit_paths_keep_the_same_settled_bill",
    "outbound_copy_prices_only_the_current_length",
    "outbound_validation_rejects_shared_detached_and_out_of_bounds_views",
    "periodic_and_recovery_dispatch_checks_start_at_the_current_delivery",
    "silent_finalizers_and_pending_await_are_quiescent",
    "accounting_and_identity", "prefix_rollback", "jobs_and_effects",
    "recovery_capacity", "crash_recovery", "disposition",
    "interruptions_discard_the_group", "ambiguous_submission", "harden_with_prefix",
    "throw_drains_fifo_and_current_view_bytes_are_copied",
    "fuel_counts_script_and_jobs_with_a_final_settled_check",
    "empty_views_consume_record_quota_and_invalid_views_do_not",
    "publication_binds_heap_frontier_proof_and_pending_batches",
    "publication::tests::publication_crash_before_and_after_commit",
    "publication::tests::publication_faults_and_disposition",
}
MAP_CONTROL_SUITES = {
    "trial_map_format": {
        "conversion_is_explicit_and_records_are_addressable",
        "conversion_refuses_a_historical_map_cursor",
        "corrupt_references_and_order_fail_at_the_adapter",
        "retiring_last_owner_survives_close_and_commit_failure",
        "successor_checkpoint_rejects_another_boot_compatible_signature",
        "dirty_checkpoint_retries_without_faulting_a_cold_sibling",
    },
    "trial_map_session": {
        "a_second_attachment_or_equal_token_copy_cannot_share_a_live_session",
        "same_value_zero_and_identity_survive_cold_resume",
        "collector_refuses_unpublished_indexed_replacement",
        "replacement_append_and_iterator_progress_commit_together_or_rewind",
        "a_corrupt_selected_marker_refuses_instead_of_becoming_a_miss",
    },
    "value.rs": {
        "value::dirty_tests::point_slot_fault_isolates_reads_from_neighbor_records",
        "value::dirty_tests::point_slot_writes_preserve_cold_tail_and_exact_export",
        "value::dirty_tests::point_slot_eviction_waits_for_the_authoritative_checkpoint",
    },
    "interp/tests.rs": {"interp::tests::indexed_map_marks_only_current_entries_of_live_owners"},
}
MAP_CONTROL_RECIPE = "recipes/native-map-controls.json"
MODES = ("smoke", "pilot", "delivery", "map_controls")
MAP_PLAN = "recipes/native-map-numeric-pilot.json"
MAP_PILOT_REQUIREMENTS = {
    "IH-WAKE-FIXTURE-1", "IH-WAKE-POINT-1", "IH-WAKE-ACCOUNTING-1",
}
BASELINE = "372e6adc087e4ca66700caa6380001a5b6cffc73"
BASELINE_DIGEST = "aa893217b4721c7d0f1f9bb8b56a1278fcb29fbc7c4efecc511a25d40386c87b"
BUILD_INPUTS = {
    ".gitmodules",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust/engine/Cargo.toml",
    "rust/engine/Cargo.lock",
    "rust/engine/rust-toolchain.toml",
    "rust/endo/Cargo.toml",
    "rust/endo/build.rs",
    "rust/endo/src/lib.rs",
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
    for path in (ROOT / "rust/endo/src").glob("ironhorse_*"):
        if path.is_dir() and not path.is_symlink():
            candidates.extend(path.rglob("*"))
        else:
            candidates.append(path)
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
    for path, mapping in inventory["review_paths"].items():
        require(path not in declared, f"review path already in production inventory: {path}")
        relative_path = Path(path)
        require(relative_path.parts[:2] in (("rust", "engine"), ("rust", "endo"))
                and ".." not in relative_path.parts, f"invalid review path: {path}")
        source = ROOT / path
        require(not source.is_symlink(), f"symlink in review inventory: {path}")
        scope = mapping["scope"]
        require((scope == "retained-review" and source.is_file())
                or (scope == "prospective-source" and not source.exists()),
                f"review path does not match its scope: {path}")
    changed = []
    for path, blob in inherited.items():
        source = ROOT / path
        payload = source.read_bytes()
        git_blob = hashlib.sha1(f"blob {len(payload)}\0".encode() + payload).hexdigest()
        if blob != git_blob or source.stat().st_mode & 0o111:
            changed.append(path)
    require(not changed, f"changed unmapped production paths: {changed}")


def audit_recipe(recipe, owned, witness_modes=MODES, review=None):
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
        require({req: obligation[mode] for req, obligation in requirements.items()
                 if mode in obligation} == mappings
                and recipe[mode].keys() == names,
                f"required {'inherited ' if mode == 'smoke' else ''}{mode} "
                "controls missing or mapped differently")
    delivery = {
        req: obligation["delivery"] for req, obligation in requirements.items()
        if "delivery" in obligation
    }
    named = {name for names in delivery.values() for name in names}
    require(named == recipe["delivery"].keys() == DELIVERY_CASES and
            all(delivery.values()), "required delivery controls missing or mapped differently")
    map_controls = [
        obligation["map_controls"] for obligation in requirements.values()
        if "map_controls" in obligation
    ]
    map_cases = set().union(*MAP_CONTROL_SUITES.values())
    require({name for names in map_controls for name in names} ==
            recipe["map_controls"].keys() == map_cases and all(map_controls),
            "required Map controls missing or mapped differently")
    mappings = {**owned, **(review or {})}
    for path, mapping in mappings.items():
        ids = mapping["requirements"]
        require(mapping["owner"] and ids and set(ids) <= requirements.keys(),
                f"invalid owner or recipe mapping: {path}")
    covered = {item for mapping in mappings.values() for item in mapping["requirements"]}
    require(covered == requirements.keys(), "requirements and ownership mapping disagree")
    for req, obligation in requirements.items():
        node = obligation["node"]
        document = (ENGINE / "spec/nodes" / f"{node}.md").read_text()
        require(re.search(rf"\b{re.escape(req)}\b", document),
                f"requirement missing from graph node: {req}")
        require(obligation["pending"], f"pending witness missing: {req}")
    for mode in witness_modes:
        audit_witnesses(recipe, mode)


def witness_paths(witness):
    return {witness["source"], *witness.get("helpers", [])}


def audit_map_control(name, witness):
    suite = next(suite for suite, cases in MAP_CONTROL_SUITES.items() if name in cases)
    if suite.endswith(".rs"):
        expected = {
            "case": name, "cwd": "rust/engine", "features": ["consensus"], "kind": "lib",
            "lock": "rust/engine/Cargo.lock", "manifest": "rust/engine/Cargo.toml",
            "package": "ironhorse-vm", "source": f"{VM}/src/{suite}",
            "suite": "ironhorse_vm", "target_source": f"{VM}/src/lib.rs",
        }
    else:
        expected = {
            "case": name, "features": ["ironhorse-vm/consensus"],
            "helpers": [f"{SQLITE}/tests/common/mod.rs"], "lock": "Cargo.lock",
            "manifest": "Cargo.toml", "package": "ironhorse-store-sqlite",
            "source": f"{SQLITE}/tests/{suite}.rs", "suite": suite,
        }
    require(witness == expected, f"{name}: Map control configuration changed")


def audit_witnesses(recipe, mode):
    for name, witness in recipe[mode].items():
        if mode == "map_controls":
            audit_map_control(name, witness)
        if mode == "delivery":
            require(name == witness["case"], f"{name}: delivery case changed")
            if name.startswith("ironhorse_delivery::"):
                require(witness == {
                    "case": name, "kind": "lib", "source": "rust/endo/src/ironhorse_delivery.rs",
                    "target_source": "rust/endo/src/lib.rs", "manifest": "Cargo.toml",
                    "lock": "Cargo.lock", "package": "endo", "features": ["native-delivery"],
                    "suite": "endo",
                }, f"{name}: Endo unit control changed")
            elif witness["package"] == "endo":
                helpers = [] if name == "harden_with_prefix" else [
                    "rust/endo/tests/ironhorse_delivery/checks.rs",
                ]
                require(witness["source"] == DELIVERY_TEST
                        and witness["suite"] == "ironhorse_delivery"
                        and witness["features"] == ["native-delivery"]
                        and witness["manifest"] == "Cargo.toml"
                        and witness["lock"] == "Cargo.lock"
                        and witness.get("helpers", []) == helpers,
                        f"{name}: Endo delivery configuration changed")
            if witness["package"] == "ironhorse-vm":
                require(witness["features"] == ["consensus", "native-view-harden"],
                        f"{name}: VM delivery configuration changed")
        for field in ("manifest", "lock", "source"):
            require((ROOT / witness[field]).is_file(), f"{name}: missing {field}: {witness[field]}")
        for path in sorted(witness_paths(witness) - {witness["source"]}):
            require((ROOT / path).is_file(), f"{name}: missing helper {path}")
        source = (ROOT / witness["source"]).read_text()
        case = witness["case"].split("::")[-1]
        declaration = rf"\bfn\s+{re.escape(case)}\s*\("
        if mode == "delivery" and witness["source"] == DELIVERY_TEST:
            declaration += rf"|^paired!\({re.escape(case)}\);"
        require(re.search(declaration, source, re.MULTILINE),
                f"{name}: named {mode} test missing from source")


def native_recipe():
    hardening = read_json(NATIVE / "recipes/uint8array-harden.json")
    delivery = read_json(NATIVE / "recipes/native-delivery.json")
    require(hardening["state"] == delivery["state"] == "provisional",
            "native recipes can only record provisional observations")
    requirements = hardening["requirements"].copy()
    for req, obligation in delivery["requirements"].items():
        inherited = requirements.get(req)
        if inherited is not None:
            require(inherited["node"] == obligation["node"],
                    f"{req}: native recipes disagree on the graph node")
            obligation = {
                **inherited, **obligation,
                "pending": f"{inherited['pending']} {obligation['pending']}",
            }
        requirements[req] = obligation
    plan = read_json(NATIVE / MAP_PLAN)
    require(plan.keys() == {
        "id", "state", "activation", "scope", "observation_packet", "requirements",
        "deferred_requirements", "historical_controls", "registration", "manual_matrix",
    } and plan["id"] == "native-map-numeric-pilot"
        and plan["state"] == "provisional" and plan["activation"] == "planned",
        "native Map recipe must remain a planning recipe until executable registration")
    pilot = plan["requirements"]
    deferred = plan["deferred_requirements"]
    require(pilot.keys() == MAP_PILOT_REQUIREMENTS
            and not (pilot.keys() & deferred.keys() or
                     (pilot.keys() | deferred.keys()) & requirements.keys()),
            "invalid or overlapping native Map planning requirements")
    for section, status in ((pilot, "planned"), (deferred, "deferred")):
        for req, obligation in section.items():
            require(obligation.keys() == {"node", "pending"},
                    f"{req}: native Map planning requirement cannot register a witness")
            requirements[req] = {
                **obligation,
                "map_plan": {
                    "recipe": f"targets/native/{MAP_PLAN}", "status": status,
                    **({"manual_matrix": plan["manual_matrix"]} if status == "planned" else {}),
                },
            }
    controls = read_json(NATIVE / MAP_CONTROL_RECIPE)
    require(controls["state"] == "provisional" and controls["id"] == "native-map-controls"
            and controls["requirements"].keys() <= pilot.keys() | deferred.keys(),
            "invalid Map controls recipe")
    for req, obligation in controls["requirements"].items():
        require(obligation.keys() == {"map_controls"}, f"{req}: invalid Map control mapping")
        requirements[req].update(obligation)
    return {
        **hardening, "delivery": delivery["delivery"], "map_controls": controls["map_controls"],
        "requirements": requirements,
    }


def load(witness_modes=MODES):
    inventory = read_json(NATIVE / "ownership.json")
    recipe = native_recipe()
    audit_inventory(inventory, current_sources())
    audit_recipe(recipe, inventory["owned_paths"], witness_modes, inventory["review_paths"])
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
        args.append("--ignored")
    if witness.get("ignored") or witness.get("show_output"):
        args.append("--show-output")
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
        ".github/workflows/ironhorse-spec.yml",
        ":(glob)rust/engine/ironhorse-*/tests/**", "rust/engine/xs-oracle/tests", SQLITE,
        ":(glob)rust/endo/tests/ironhorse_*.rs", "rust/endo/tests/ironhorse_delivery",
    ])
    return {path for path in inputs.rstrip("\0").split("\0")
            if "__pycache__" not in Path(path).parts
            and not path.startswith("rust/engine/targets/native/evidence/")}


def fingerprint(output, mode="smoke"):
    paths = current_sources() | tracked_inputs()
    if mode == "delivery":
        paths |= DELIVERY_GENERATED
        paths |= set(command([
            "git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--",
            "rust/endo/src", "rust/endo/xsnap", "rust/endo_iroh",
            "package.json", "yarn.lock", ".yarnrc.yml", "packages/daemon/scripts",
        ]).split("\0")) - {""}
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
    inputs = fingerprint(output, mode)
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
    require(inputs == fingerprint(output, mode), f"inputs changed during {mode} run")
    write_json(output / "observation.json", {"inputs": inputs, mode: observations})
    print(f"Recorded {len(observations)} {mode} verdicts in {output}")


def verify(output, recipe, mode="smoke"):
    record = read_json(output / "observation.json")
    require(record["inputs"] == fingerprint(output, mode), "observation inputs changed")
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
    review = inventory["review_paths"]
    requirements = recipe["requirements"]
    cited = {
        req for req, obligation in requirements.items()
        for mode in MODES for name in obligation.get(mode, [])
        if query in witness_paths(recipe[mode][name])
    }
    if query in requirements:
        direct = {query}
    elif query in owned or query in review or cited:
        mapping = owned.get(query, review.get(query, {}))
        direct = set(mapping.get("requirements", [])) | cited
    elif query in inventory["inherited_unmapped"]:
        raise GateError(f"inherited production path has no mapped witness: {query}")
    else:
        raise GateError(f"unknown requirement or mapped path: {query}")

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
                    for name in requirements[req].get("smoke", [])
                },
                "pilot_witness": {
                    name: {"cwd": recipe["pilot"][name].get("cwd", "."),
                           "command": cargo_test(recipe["pilot"][name])}
                    for name in requirements[req].get("pilot", [])
                },
                "delivery_witness": {
                    name: {"cwd": recipe["delivery"][name].get("cwd", "."),
                           "command": cargo_test(recipe["delivery"][name]),
                           "paths": sorted(witness_paths(recipe["delivery"][name]))}
                    for name in requirements[req].get("delivery", [])
                },
                "pending_witness": requirements[req]["pending"],
                **({
                    "map_plan": requirements[req]["map_plan"],
                    "map_controls": {
                        name: {"cwd": recipe["map_controls"][name].get("cwd", "."),
                               "command": cargo_test(recipe["map_controls"][name]),
                               "paths": sorted(witness_paths(recipe["map_controls"][name]))}
                        for name in requirements[req].get("map_controls", [])
                    },
                    "review_paths": {
                        path: {"owner": mapping["owner"], "scope": mapping["scope"]}
                        for path, mapping in review.items() if req in mapping["requirements"]
                    },
                } if "map_plan" in requirements[req] else {}),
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
        modes = observation.add_mutually_exclusive_group()
        modes.add_argument("--pilot", dest="mode", action="store_const", const="pilot")
        modes.add_argument("--m3", dest="mode", action="store_const", const="delivery")
        modes.add_argument("--m4", dest="mode", action="store_const", const="map_controls")
        observation.set_defaults(mode="smoke")
    args = parser.parse_args()
    try:
        witness_modes = MODES if args.action == "audit" else ()
        if args.action in ("run", "verify"):
            witness_modes = (args.mode,)
        inventory, recipe = load(witness_modes)
        if args.action == "audit":
            print(f"Audited {len(inventory['owned_paths'])} owned and "
                  f"{len(inventory['inherited_unmapped'])} inherited production paths")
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
