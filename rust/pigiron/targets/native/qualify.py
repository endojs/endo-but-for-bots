#!/usr/bin/env python3
"""Run the bounded PigIron native integration qualification recipe."""

import argparse
from collections import Counter
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


PROJECT = Path(__file__).resolve().parents[2]
ROOT = PROJECT.parents[1]
RECIPE = Path(__file__).with_name("async-generators.json")
REGISTRIES = PROJECT / "spec" / "registries"
WORKFLOW = PROJECT / ".specgraph" / "workflow"
CARGO_ENV = {
    key: val for key, val in os.environ.items()
    if not key.startswith(("CARGO_", "RUST")) or key == "CARGO_HOME"
}
CARGO_ENV.update(CARGO_INCREMENTAL="0", CARGO_PROFILE_TEST_DEBUG="0", CARGO_TERM_COLOR="never")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(value):
    return hashlib.sha256(value).hexdigest()


def json_digest(data):
    return digest(json.dumps(data, sort_keys=True, separators=(",", ":")).encode())


def file_digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def manifest(paths):
    files = {}
    for path in paths:
        for item in sorted(path.rglob("*")) if path.is_dir() else [path]:
            if "__pycache__" in item.parts:
                continue
            label = item.relative_to(ROOT).as_posix()
            require(not item.is_symlink(), f"symlink in evidence scope: {label}")
            if item.is_file():
                files[label] = file_digest(item)
    return {"files": files, "sha256": json_digest(files)}


def inputs():
    build_files = [PROJECT / part for part in ("src", "gen", "browser", "conformance", "Cargo.toml")]
    build_files += [ROOT / name for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml")]
    build_files += [path for parent in [ROOT, *ROOT.parents, Path(CARGO_ENV.get("CARGO_HOME", Path.home() / ".cargo"))]
                    for path in [parent / ".cargo" / "config", parent / ".cargo" / "config.toml"]
                    if path.is_file() and path.is_relative_to(ROOT)]
    checks = [PROJECT / part for part in ("tests", "spec", "targets")]
    return {"implementation": manifest(build_files), "checksAndContracts": manifest(checks)}


class Run:
    def __init__(self, out):
        self.out = out

    def __call__(self, label, command, accepted=(0,), timeout=1800):
        stdout = self.out / f"{label}.stdout"
        stderr = self.out / f"{label}.stderr"
        (self.out / f"{label}.command.json").write_text(json.dumps([str(arg) for arg in command]) + "\n")
        with stdout.open("w") as output, stderr.open("w") as errors:
            run = subprocess.run(command, cwd=ROOT, env=CARGO_ENV, stdout=output,
                                 stderr=errors, timeout=timeout, check=False)
        require(run.returncode in accepted, f"{label}: exit {run.returncode}; see {stderr}")
        return run.returncode, stdout.read_text()

    def cargo(self, label, command, target, features, *args):
        return self(label, ["cargo", command, "--offline", "--locked", "--package", "pigiron",
                            "--target", target, "--no-default-features", "--features", ",".join(features),
                            *args])[1]


def graph(run, recipe, result):
    workflow_version = (WORKFLOW / "VERSION").read_text().strip()
    sources = json.loads((PROJECT / "spec" / "sources.json").read_text())
    require(workflow_version == sources["specgraph"]["commit"], "installed graph workflow revision differs from sources.json")
    command = ["node", WORKFLOW / "tools/specgraph.ts", "--root", PROJECT, "--json"]
    status = json.loads(run("graph-status", [*command, "status"])[1])
    require(not status["errors"], "spec graph has errors")
    nodes = {entry["id"]: entry for entry in status["nodes"]}
    node = nodes[recipe["node"]]
    leaf = recipe["generatedLeaf"]
    predecessor = recipe["predecessor"]
    require(set(node["depends"]) == {leaf, predecessor}, "recipe dependency roles differ from graph")
    require(set(node["requirementIds"]) == recipe["residual"].keys(), "recipe must cover each graph requirement")
    result["graph"] = {"workflow": workflow_version, "notes": status["notes"],
                       "node": node, "predecessorContract": nodes[predecessor], "generatedLeaf": nodes[leaf]}
    require(nodes[leaf]["status"] == "fresh", f"{leaf}: generated leaf must be fresh")
    checked = json.loads(run("check-leaf", [*command, "check", leaf])[1])
    require(checked["ok"] and len(checked["units"]) == 1, f"{leaf}: expected one checked leaf")
    unit = checked["units"][0]
    tests = unit["tests"]
    require(unit["id"] == leaf and unit["ok"] and tests["ok"] and tests["tests"] > 0
            and tests["pass"] == tests["tests"], f"{leaf}: cited checks did not pass")
    result["graph"]["generatedLeafCheck"] = {
        "outcome": "pass",
        "lockSha256": file_digest(PROJECT / "gen" / leaf / "lock.json"),
        "checks": json.loads(tests["output"])["results"],
    }


def artifacts(cargo_output):
    return [record for line in cargo_output.splitlines()
            if (record := json.loads(line))["reason"] == "compiler-artifact" and record["executable"]]


def select(records, target, features, test):
    source = (PROJECT / target["source"]).resolve()
    matches = [record for record in records
               if record["target"]["name"] == target["name"]
               and ("rlib" if target["kind"] == "lib" else target["kind"]) in record["target"]["kind"]
               and Path(record["target"]["src_path"]).resolve() == source
               and record["profile"]["test"] == test]
    require(len(matches) == 1, f"{target['kind']} {target['name']}: expected one matching Cargo executable")
    record = matches[0]
    require(set(record["features"]) == set(features), f"{target['name']}: unexpected effective features")
    executable = Path(record["executable"])
    return executable, {"kind": target["kind"], "name": target["name"], "source": target["source"],
                        "features": record["features"], "profile": record["profile"],
                        "executableSha256": file_digest(executable)}


def witness_outcome(name, code, stdout):
    completions = [line for line in stdout.splitlines() if line.startswith(f"test {name} ... ")]
    summaries = re.findall(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;", stdout, re.M)
    verdicts = [
        (0, "ok", ("ok", "1", "0", "0"), "pass"),
        (0, "ignored", ("ok", "0", "0", "1"), "ignored"),
        (101, "FAILED", ("FAILED", "0", "1", "0"), "fail"),
    ]
    for exit_code, completion, summary, outcome in verdicts:
        if code == exit_code and summaries == [summary] and len(completions) == 1:
            if completions[0].removeprefix(f"test {name} ... ").split(",")[0] == completion:
                return outcome
    if not completions and code == 0 and summaries == [("ok", "0", "0", "0")]:
        return "missing"
    return "error"


def test_cargo(run, recipe, target, result):
    features = recipe["features"]
    targets = recipe["targets"]
    flags = [flag for spec in targets
             for flag in (["--lib"] if spec["kind"] == "lib" else [f"--{spec['kind']}", spec["name"]])]
    records = artifacts(run.cargo("cargo-tests", "test", target, features,
                                  "--no-run", "--message-format=json", *flags))
    for spec in targets:
        executable, evidence = select(records, spec, features, test=True)
        result["cargoTargets"].append(evidence)
        for requirement, names in spec["tests"].items():
            require(names and len(set(names)) == len(names), f"{spec['name']}: invalid witness list")
            for index, name in enumerate(names):
                label = f"test-{spec['name']}-{requirement}-{index}"
                code, stdout = run(label, [executable, "--exact", name, "--test-threads", "1"],
                                   accepted=range(-128, 256), timeout=180)
                result["requirements"][requirement]["witnesses"].append(
                    {"target": spec["name"], "name": name, "outcome": witness_outcome(name, code, stdout),
                     "log": f"{label}.stdout"})


def check_shard(shard, report):
    with (REGISTRIES / shard["ledger"]).open() as stream:
        ids = [row["case_id"] for row in csv.DictReader(stream, delimiter="\t")
               if "family" not in shard or row["family"] == shard["family"]]
    expected = set(ids)
    selected = expected.copy()
    require(len(selected) == len(ids) > 0, f"{shard['name']}: invalid expected IDs")
    rows = []
    counts = Counter()
    require("diagnostic" not in report, "expected original Test262 harness report")
    for case in report["cases"]:
        case_id = f"{case['path']}#{case['variant']}"
        if case_id not in expected:
            continue
        require(case_id in selected, f"duplicate Test262 case {case_id}")
        selected.remove(case_id)
        counts[case["outcome"]] += 1
        rows.append([case_id] + [case.get(key) for key in ("outcome", "reason", "negative", "reply")])
    require(not selected, f"{shard['name']}: missing {len(selected)} declared case rows")
    verdicts = json_digest(sorted(rows))
    require(counts == shard["counts"] == report["executionScope"]["outcomes"]
            and verdicts == shard["verdictSha256"],
            f"{shard['name']}: original harness observations changed ({dict(counts)}, {verdicts})")
    return {"name": shard["name"], "outcome": "recorded", "counts": dict(counts), "verdictSha256": verdicts}


def test262(run, recipe, target, corpus, result):
    adapter = {"kind": "bin", "name": "pigiron-test262", "source": "conformance/bin.rs"}
    records = artifacts(run.cargo("cargo-test262", "build", target, recipe["features"],
                                  "--release", "--bin", adapter["name"], "--message-format=json"))
    executable, evidence = select(records, adapter, recipe["features"], test=False)
    result["cargoTargets"].append(evidence)
    for shard in recipe["shards"]:
        name = shard["name"]
        path = run.out / f"{name}.json"
        code, _ = run(name, ["node", PROJECT / "conformance/test262.mjs", "--target", "native",
                             "--corpus", corpus, "--engine", executable, "--script-profile",
                             str(recipe["scriptProfile"]), "--shard", name, "--report", path], accepted=(1,))
        report = json.loads(path.read_text())
        require(report["target"] == "native" and report["shard"] == name
                and report["scriptProfile"] == recipe["scriptProfile"]
                and report["adapter"]["sha256"] == evidence["executableSha256"],
                f"{name}: unexpected Test262 provenance")
        record = {**check_shard(shard, report), "runnerExit": code,
                  "report": path.name, "reportSha256": file_digest(path),
                  **{key: report[key] for key in ("corpusRevision", "corpusTreeSha256", "selectorSha256")}}
        result["requirements"]["ASYNCGEN-QUAL-1"]["witnesses"].append(record)
        if name == "async-generators-development":
            result["requirements"]["ASYNCGEN-GRAMMAR-1"]["witnesses"].append(record)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", required=True, type=lambda path: Path(path).resolve())
    parser.add_argument("--out", required=True, type=lambda path: Path(path).resolve(),
                        help="new evidence directory outside the checkout")
    args = parser.parse_args()
    require(not args.out.is_relative_to(ROOT), "use an output directory outside the checkout")
    recipe = json.loads(RECIPE.read_text())
    require(recipe["schema"] == 1, "unsupported qualification recipe")
    args.out.mkdir()
    CARGO_ENV["CARGO_TARGET_DIR"] = str(args.out / "cargo-target")
    run = Run(args.out)
    result = {"schema": 1, "node": recipe["node"], "outcome": "error", "cargoTargets": [],
              "requirements": {key: {"outcome": "incomplete", "witnesses": [], "residual": residual}
                               for key, residual in recipe["residual"].items()}}
    try:
        result["inputs"] = inputs()
        toolchain = {command: run(command, [command, "-Vv" if command != "node" else "--version"])[1].strip()
                     for command in ("rustc", "cargo", "node")}
        target = re.search(r"^host: (\S+)$", toolchain["rustc"], re.M)[1]
        result["native"] = {"target": target, "toolchain": toolchain, "features": recipe["features"]}
        graph(run, recipe, result)
        run.cargo("cargo-dependencies", "tree", target, recipe["features"],
                  "--edges", "features", "--prefix", "none")
        result["native"]["dependencyFeatures"] = "cargo-dependencies.stdout"
        test_cargo(run, recipe, target, result)
        result["requirements"]["ASYNCGEN-REALM-1"]["witnesses"].append(
            {"name": recipe["generatedLeaf"], "outcome": "pass", "log": "check-leaf.stdout"})
        test262(run, recipe, target, args.corpus, result)
        require(inputs() == result["inputs"], "qualification inputs changed during the run")
        missing = [name for name, requirement in result["requirements"].items()
                   if not requirement["witnesses"]]
        require(not missing, f"graph requirements without a native witness: {', '.join(missing)}")
        result["outcome"] = "bounded-witnesses-observed"
    except (OSError, ValueError, KeyError, IndexError, subprocess.SubprocessError) as error:
        result["error"] = str(error)
    finally:
        for requirement in result["requirements"].values():
            outcomes = {witness["outcome"] for witness in requirement["witnesses"]}
            if outcomes - {"pass", "recorded"}:
                requirement["outcome"] = "failed"
                if result["outcome"] != "error":
                    result["outcome"] = "failed"
        if result["outcome"] != "error":
            for requirement in result["requirements"].values():
                if requirement["outcome"] == "incomplete" and requirement["witnesses"]:
                    requirement["outcome"] = "partial"
        (args.out / "qualification.json").write_text(json.dumps(result, indent=2) + "\n")
        print(f"{result['outcome']}: {args.out / 'qualification.json'}")
        if "error" in result:
            print(result["error"])
    return 0 if result["outcome"] == "bounded-witnesses-observed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
