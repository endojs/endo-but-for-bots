#!/usr/bin/env python3
"""Inventory the integrated engine and run the profile 47 qualification pilot."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib

from admission import owners_ok, recipe_ok, review_ok
from qualify import (
    CARGO_ENV, PROJECT, ROOT, WORKFLOW, Run, artifacts, file_digest, inputs,
    json_digest, manifest, require, select, witness_outcome,
)

HERE = Path(__file__).resolve().parent
TOOL = WORKFLOW / "tools/specgraph.ts"
ROLES = ("implementer", "checks", "adversary", "adjudicator")
BUILD_ENV = {"CARGO_PROFILE_TEST_OPT_LEVEL": "2", "CARGO_PROFILE_TEST_DEBUG": "0",
             "CARGO_INCREMENTAL": "0"}


def load(path):
    def unique(items):
        result = dict(items)
        require(len(items) == len(result), f"duplicate JSON key in {path}")
        return result
    return json.loads(path.read_text(), object_pairs_hook=unique)


def save(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")


def graph(*command):
    version = load(PROJECT / "spec/sources.json")["specgraph"]["commit"]
    require((WORKFLOW / "VERSION").read_text().strip() == version, "wrong specgraph revision")
    run = subprocess.run(["node", TOOL, "--root", PROJECT, "--json", *command],
                         capture_output=True, text=True, cwd=ROOT)
    require(run.returncode == 0, f"specgraph {command}: {run.stderr or run.stdout[:1200]}")
    data = json.loads(run.stdout)
    if command == ("status",):
        # The pinned target publishes scoped digest failures in text notes only.
        human = subprocess.check_output(["node", TOOL, "--root", PROJECT, "status"],
                                        cwd=ROOT, text=True)
        require("scoped Rust inputs changed" not in human, "stale scoped Rust inputs")
    return data


def sources(project):
    """Discover new source trees too. Test suites and spec examples are evidence."""
    excluded = {"tests", "spec", "targets", ".specgraph", ".upstream", "target", ".git"}
    result = set()
    for root in project.iterdir():
        if root.name in excluded:
            continue
        for path in ([root] if not root.is_dir() or root.is_symlink() else [root, *root.rglob("*")]):
            rel = path.relative_to(project)
            require(not path.is_symlink(), f"linked source: {rel}")
            if rel.parts[0] == "gen" and rel.parts[2:3] == ("check",):
                continue
            if path.is_file() and path.suffix in {".rs", ".js", ".mjs", ".cjs", ".ts", ".c", ".h"}:
                result.add(rel.as_posix())
    return result


def check_baseline(status, pending, baseline):
    fresh = {n["id"] for n in status["nodes"] if n["status"] == "fresh"}
    lost = set(baseline["locked"]) - fresh
    require(not lost, f"previously locked units no longer fresh: {sorted(lost)}")
    require(pending == set(baseline["pendingGenerated"]),
            f"review and update generated debt inventory: {sorted(pending)}")
    require(set(status["units"]) == fresh | pending, "unclassified generated unit")
    require(not (pending & fresh), "retire resolved debt from baseline")


def validate_slice(recipe, baseline, owners, reqs):
    declared = baseline["coldMap"]
    witnesses = declared["witnesses"]
    recipe_ok(recipe, owners, set(reqs), set(witnesses))
    for key in ("profile", "features"):
        require(recipe[key] == declared[key], f"review changed {key}")
    require(set(recipe["requirements"]) == set(declared["requirements"]),
            "slice lost or added requirements without review")
    used = {w for entry in recipe["requirements"].values() for w in entry["witnesses"]}
    require(used == set(witnesses), "slice lost a required witness")
    require(json_digest(recipe) == declared["recipeSha256"],
            "changed claim, path or witness edge needs independent baseline review")
    for name, props in witnesses.items():
        target, test = name.split("::")
        require(re.fullmatch(r"\w+", target) and re.fullmatch(r"\w+", test), f"bad test {name}")
        text = (PROJECT / f"tests/{target}.rs").read_text()
        require(len(re.findall(rf"^fn {test}\(", text, re.M)) == 1, f"missing or ambiguous {name}")
        require(type(props["ignored"]) is bool, f"bad ignored flag for {name}")


def catalog():
    status = graph("status")
    nodes = {n["id"]: n for n in status["nodes"]}
    reqs = {req: n["id"] for n in status["nodes"] for req in n["requirementIds"]}
    constraints = {req: c for c in status["constraints"] for req in c["requirements"]}
    owners = load(HERE / "ownership.json")
    owners_ok(sources(PROJECT), owners, set(nodes))
    baseline = load(HERE / "baseline.json")
    recipe = load(HERE / "cold-map.json")
    validate_slice(recipe, baseline, owners, reqs)
    pending = {name for name in status["units"] if not (PROJECT / "gen" / name / "lock.json").is_file()}
    check_baseline(status, pending, baseline)
    cargo = tomllib.loads((PROJECT / "Cargo.toml").read_text())
    require(set(recipe["features"]) <= cargo["features"].keys(), "unknown feature")
    for table in [cargo, *cargo.get("target", {}).values()]:
        for dep in table.get("dependencies", {}).values():
            if isinstance(dep, dict) and "path" in dep:
                path = dep["path"]
                require(path in {f"gen/{name}" for name in status["units"]},
                        f"unmanaged path dependency {path}")
    by_node = defaultdict(list)
    for path, responsibilities in owners.items():
        for name in responsibilities:
            by_node[name].append(path)
    refs = defaultdict(list)
    candidates = [PROJECT / path for path in owners] + list((PROJECT / "tests").rglob("*.rs"))
    candidates += list((PROJECT / "gen").glob("*/check/**/*.rs"))
    for file in sorted(candidates):
        for number, line in enumerate(file.read_text().splitlines(), 1):
            if not line.lstrip().startswith("//"):
                continue
            for req in set(re.findall(r"\b[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+\b", line)):
                if req not in reqs and req not in constraints:
                    continue
                refs[req].append(f"{file.relative_to(PROJECT)}:{number}")
    ledger = {}
    for req, owner in sorted(reqs.items()):
        entry = recipe["requirements"].get(req)
        ledger[req] = dict(node=owner, unit=nodes[owner]["status"], citations=refs[req],
                           mapping=entry, integration="mapped" if entry else "specified",
                           independentReview="unestablished", adversarialReview="unestablished")
    for req, rule in constraints.items():
        applies = sorted(name for name, node in nodes.items() if node["target"] in rule["targets"]
                         and (rule["scope"] == "all" or name in rule["scope"]))
        ledger[req] = dict(node=rule["id"], unit="constraint", applies=applies,
                           citations=refs[req], mapping=None, integration="specified",
                           independentReview="unestablished", adversarialReview="unestablished")
    generated = set(baseline["coldMap"]["generated"])
    require(generated and generated <= set(status["units"]), "missing pilot build dependency")
    impacted = generated | {reqs[r] for r in recipe["requirements"]}
    while True:
        more = {dep for name in impacted for dep in nodes[name]["depends"]} - impacted
        if not more:
            break
        impacted.update(more)
    affected = set(constraints) | {r for r, name in reqs.items() if name in impacted}
    blockers = [f"unlocked: {name}" for name in sorted(pending & impacted)]
    blockers += [f"historical witness: {name}" for name, props in baseline["coldMap"]["witnesses"].items()
                 if props.get("origin") != "independent"]
    blockers += [f"blocking hole: {h['id']}" for h in status["holes"]
                 if h["status"] == "open" and h.get("blocks") and affected.intersection(h["about"])]
    return dict(requirements=ledger, sources=dict(by_node), blockers=blockers, qualified=False,
                notes=status["notes"], nodes=nodes, recipe=recipe, baseline=baseline)


def impact(data, req):
    require(req in data["requirements"], f"unknown requirement {req}")
    entry = data["requirements"][req]
    seen = set(entry.get("applies", [entry["node"]]))
    while True:
        added = {name for name, node in data["nodes"].items() if seen.intersection(node["depends"])}
        if not added - seen:
            break
        seen.update(added)
    config = data["baseline"]["coldMap"]
    return {**entry, "configuration": {k: config[k] for k in ("profile", "backend", "features")}
            if entry["mapping"] else None, "ownedPaths": data["sources"].get(entry["node"], []),
            "reviewDependants": sorted(seen - {entry["node"]})}


def fingerprint():
    # Conservatively cover all builds and graph records, including previously unmapped code.
    groups = inputs()
    groups["extra"] = manifest([PROJECT / p for p in sources(PROJECT)] + [WORKFLOW / "VERSION"]
                               + list((WORKFLOW / "tools").glob("*.ts"))
                               + list((WORKFLOW.parent / "targets/ts").glob("*.ts")))
    groups["build"] = BUILD_ENV
    groups["toolchain"] = {cmd: subprocess.check_output([cmd, "-vV"], cwd=ROOT,
                                                       env=CARGO_ENV, text=True)
                           for cmd in ("rustc", "cargo")}
    return json_digest(groups)


def packet_files():
    # A reviewed allowlist. Decisions and trailing reports can disclose past results.
    files = {}
    for name in ("aot", "heap", "language", "meter", "persistent-map", "realm",
                 "sqlite", "store", "turn", "vat-wake"):
        path = f"spec/nodes/{name}.md"
        text = (PROJECT / path).read_text()
        sections = re.split(r"(?m)^## ", text)[1:]
        selected = ["## " + s for s in sections if s.splitlines()[0] in
                    ("Contract", "First syscall primitive", "Requirements", "Vectors")]
        require(len(selected) >= 3, f"review incomplete spec input: {path}")
        files[path] = "".join(selected).encode()
    return files


def packet_manifest(files):
    from qualify import digest
    hashes = {path: digest(text) for path, text in files.items()}
    return {"files": hashes, "sha256": json_digest(hashes)}


def packets(out):
    files = packet_files()
    approved = packet_manifest(files)
    require(approved["sha256"] == load(HERE / "baseline.json")["coldMap"]["packetSha256"],
            "review changed contract excerpts before issuing role packets")
    for role in ("implementer", "checks"):
        root = out / role
        for path, content in files.items():
            dst = root / path
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes(content)
            require(file_digest(dst) == approved["files"][path],
                    "changed contract while issuing packets")
    save(out / "packet.json", approved)
    print("Separate contract copies prepared. Run roles with access only to their own copy.")


def native_host():
    return next(line[6:] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True, env=CARGO_ENV, cwd=ROOT).splitlines() if line.startswith("host: "))


def build_command(data):
    features = data["recipe"]["features"]
    witnesses = data["baseline"]["coldMap"]["witnesses"]
    targets = sorted({name.split("::")[0] for name in witnesses})
    flags = [arg for target in targets for arg in ("--test", target)]
    return ["cargo", "test", "--offline", "--locked", "--package", "pigiron",
            "--target", native_host(), "--no-default-features", "--features", ",".join(features),
            "--no-run", "--message-format=json", *flags]


def commands(data, build_stdout):
    require(build_stdout.strip() and json.loads(build_stdout.splitlines()[-1]) ==
            {"reason": "build-finished", "success": True},
            "missing successful Cargo completion")
    built = artifacts(build_stdout)
    manifests = {Path(row["manifest_path"]) for line in build_stdout.splitlines()
                 if (row := json.loads(line))["reason"] == "compiler-artifact"}
    generated = {p.parent.name for p in manifests if p.is_relative_to(PROJECT / "gen")}
    require(generated == set(data["baseline"]["coldMap"]["generated"]),
            "review changed Cargo dependency closure")
    witnesses = data["baseline"]["coldMap"]["witnesses"]
    for i, (name, props) in enumerate(sorted(witnesses.items())):
        target, test = name.split("::")
        spec = {"kind": "test", "name": target, "source": f"tests/{target}.rs"}
        binary, evidence = select(built, spec, data["recipe"]["features"], test=True)
        args = [str(binary), "--exact", test, "--test-threads", "1", "--show-output"]
        if props["ignored"]:
            args.append("--ignored")
        yield f"witness-{i}", name, args, evidence


def check_output(name, code, stdout):
    test = name.split("::")[1]
    # libtest --show-output encloses captured subprocess reports between these
    # markers. Require both the parent's verdict and each child's own summary.
    sections = stdout.split("\nsuccesses:\n")
    require(len(sections) == 3 and sections[2].lstrip().startswith(test + "\n"),
            f"malformed parent output: {name}")
    outer = sections[0] + "\n" + sections[2]
    require(witness_outcome(test, code, outer) == "pass", f"no exact passing verdict: {name}")
    if name == "vat_wake::cold_bound_object_map_profile47_at_two_scales":
        children = sections[1].split("\nrunning 1 test\n")[1:]
        require(len(children) == 2, "missing two-scale child runs")
        expected = "reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"
        for size, child in zip(("1024", "1000000"), children, strict=True):
            require(witness_outcome("cold_guest_child", 0, child) == "pass",
                    f"missing cold process verdict at {size}")
            counts = re.findall(r"^profile 47 bound Map\.get at (\d+): ([^;]+);", child, re.M)
            require(counts == [(size, expected)] and f"bound object wake {expected}" in child,
                    f"missing two-scale evidence at {size}")


def execute(data, out, start):
    run = Run(out)
    build_code, build_stdout = run("build", build_command(data))
    results = {}
    for label, name, args, evidence in commands(data, build_stdout):
        code, stdout = run(label, args)
        check_output(name, code, stdout)
        results[name] = {"outcome": "pass", "binary": evidence, "exit": code, "log": label + ".stdout"}
        print(f"Observed {name}", flush=True)
    require(fingerprint() == start, "inputs changed while running")
    report = {"inputs": start, "host": native_host(), "results": results, "scope": data["recipe"],
              "backend": data["baseline"]["coldMap"]["backend"],
              "buildExit": build_code, "buildEnv": BUILD_ENV,
              "outcome": "observed", "blockers": data["blockers"],
              "logs": {p.name: file_digest(p) for p in sorted(out.iterdir())}}
    save(out / "observation.json", report)
    print("Historical observations reproduced. Qualification pending.")


def verify(data, out):
    report = load(out / "observation.json")
    require(report["inputs"] == fingerprint(), "stale observation inputs")
    require(report["outcome"] == "observed" and report["scope"] == data["recipe"]
            and report["blockers"] == data["blockers"]
            and report["backend"] == data["baseline"]["coldMap"]["backend"], "scope mismatch")
    require(report["host"] == native_host() and report["buildEnv"] == BUILD_ENV
            and report["buildExit"] == 0 and load(out / "build.command.json") == build_command(data),
            "wrong native build")
    witnesses = data["baseline"]["coldMap"]["witnesses"]
    require(set(report["results"]) == set(witnesses), "incomplete observation")
    for label in ["build", *(f"witness-{i}" for i in range(len(witnesses)))]:
        for suffix in (".command.json", ".stdout", ".stderr"):
            name = label + suffix
            require(file_digest(out / name) == report["logs"][name], f"changed log {name}")
    for label, name, args, evidence in commands(data, (out / "build.stdout").read_text()):
        row = report["results"][name]
        require(load(out / (label + ".command.json")) == args and row["binary"] == evidence
                and row["log"] == label + ".stdout" and row["outcome"] == "pass",
                f"wrong command or executable for {name}")
        check_output(name, row["exit"], (out / row["log"]).read_text())
    return report


def review_evidence(data, report, reviews):
    # Reviewed records live outside the measured input tree to avoid a cyclic digest.
    # Never accept a caller-supplied JSON assertion as the authority for promotion.
    def committed(path):
        path = reviews / path
        require(not path.is_symlink() and path.resolve().is_relative_to(reviews), "linked evidence")
        git_path = path.relative_to(ROOT)
        expected = subprocess.check_output(["git", "show", f"HEAD:{git_path}"], cwd=ROOT)
        require(path.read_bytes() == expected, f"uncommitted review record {path}")
        return path

    review = load(committed("review.json"))
    review_ok(review, report["inputs"], set(data["recipe"]["requirements"]))
    require(load(committed("observation.json")) == report, "review covers a different observation")
    for role in ROLES:
        record = review["roles"][role]
        submission = committed(f"{role}/submission.json")
        require(file_digest(submission) == record["submission"], f"changed {role} submission")
        if role in ROLES[:2]:
            require(record["packet"] == packet_manifest(packet_files())["sha256"]
                    == data["baseline"]["coldMap"]["packetSha256"], "stale blind packet")
            files = {path for entry in data["recipe"]["requirements"].values()
                     for path in entry["implementation"]} if role == "implementer" else {
                         f"tests/{name.split('::')[0]}.rs" for name in report["results"]}
            require(load(submission) == {path: file_digest(PROJECT / path) for path in files},
                    f"{role} submissions differ from executed files")
    ruling = load(committed("adjudicator/submission.json"))
    require(ruling == {"observation": json_digest(report), "requirements": review["requirements"],
                       "adversary": review["roles"]["adversary"]["submission"], "clean": True},
            "adjudication does not match the evidence")
    adverse = load(committed("adversary/submission.json"))
    for req, verdict in review["requirements"].items():
        for mutant in verdict["mutants"]:
            witness = mutant["witness"]
            require(witness in data["recipe"]["requirements"][req]["witnesses"],
                    f"{req}: unrelated mutation witness")
            trial = adverse[req][mutant["name"]]
            require(trial["inputs"] == report["inputs"] and trial["witness"] == witness
                    and trial["exit"] == 101 and trial["patch"].strip()
                    and "assertion" in trial["stdout"]
                    and witness_outcome(witness.split("::")[1], trial["exit"], trial["stdout"]) == "fail",
                    f"{req}: missing adverse assertion failure")


def accept(data, out):
    report = verify(data, out)
    require(not data["blockers"], "promotion blocked: " + ", ".join(data["blockers"]))
    require(not data["notes"], f"unverified upstream inputs: {data['notes']}")
    review_evidence(data, report, PROJECT / "reviews/cold-map" / report["inputs"])
    require(graph("check", *data["baseline"]["coldMap"]["generated"])["ok"],
            "generated dependency checks failed")
    with tempfile.TemporaryDirectory() as fresh:
        execute(data, Path(fresh), report["inputs"])
        require(verify(data, Path(fresh))["results"] == report["results"], "replay changed verdicts")
    print(json.dumps({"qualified": True, "inputs": report["inputs"], "scope": report["scope"],
                      "backend": report["backend"],
                      "requirements": {r: {"integration": "qualified", "independentReview": "approved",
                                           "adversarialReview": "approved"}
                                       for r in report["scope"]["requirements"]}}, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser("audit")
    sub.add_parser("status").add_argument("--observations", type=Path)
    sub.add_parser("impact").add_argument("requirement")
    for cmd in ("packets", "run", "verify", "accept"):
        action = sub.add_parser(cmd)
        action.add_argument("directory", type=Path)
    args = parser.parse_args()
    CARGO_ENV.update(BUILD_ENV)
    start = fingerprint() if args.cmd in ("run", "accept") else None
    data = catalog()
    if args.cmd == "audit":
        print(f"{len(sources(PROJECT))} owned sources, {len(data['requirements'])} requirements, "
              f"{len(data['recipe']['requirements'])} pilot mappings")
        print("Qualification pending:", ", ".join(data["blockers"]))
    elif args.cmd == "status":
        if args.observations:
            verify(data, args.observations)
            for req in data["recipe"]["requirements"]:
                data["requirements"][req]["integration"] = "observed"
        print(json.dumps(data, indent=2))
    elif args.cmd == "impact":
        print(json.dumps(impact(data, args.requirement), indent=2))
    else:
        out = args.directory.resolve()
        require(not out.is_relative_to(ROOT), "use a directory outside the checkout")
        if args.cmd in ("packets", "run"):
            out.mkdir(parents=True, exist_ok=False)
            if args.cmd == "packets":
                packets(out)
            else:
                execute(data, out, start)
        elif args.cmd == "verify":
            verify(data, out)
            print("Observation current. This does not grant acceptance.")
        else:
            require(start == fingerprint(), "inputs changed during inventory")
            accept(data, out)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(f"workflow: {exc}")
