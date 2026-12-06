#!/usr/bin/env python3
"""Record and replay provisional native IH-AOT-TRIAL-1 literal observations."""

import argparse
import importlib.util
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from workflow import (
    ENGINE, NATIVE, ROOT, GateError, command, digest, fingerprint, load, read_json,
    require, write_json,
)

PACKET = NATIVE / "fixtures/native-aot-trial"
INDEPENDENT = PACKET / "independent"
LOADER = "ih_aot_loader"
PRODUCER = "ih_aot_compile"
PACKAGES = {LOADER: "ironhorse-vm", PRODUCER: "ironhorse-compile"}
VM_FEATURES = {"consensus", "deterministic-math"}
BLOCKED = {"ironhorse-compile", "ironhorse-runtime", "xs-oracle", "xsnap"}


def process(logs, name, args, cwd, timeout=10):
    result = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL,
                            capture_output=True, timeout=timeout, check=False)
    record = {"args": list(map(str, args)), "exit": result.returncode}
    for stream in ("stdout", "stderr"):
        log = logs / f"{name}.{stream}"
        log.write_bytes(getattr(result, stream))
        record[f"{stream}_sha256"] = digest(log)
    return record, result


def checksum_manifest(path, base):
    paths = {}
    for line in path.read_text().splitlines():
        expected, name = line.split("  ", 1)
        file = base / name
        require(not Path(name).is_absolute() and ".." not in Path(name).parts
                and name not in paths and file.is_file() and not file.is_symlink(),
                f"{path.name}: invalid checksum path {name}")
        require(digest(file) == expected, f"{path.name}: checksum differs for {name}")
        paths[name] = expected
    require(paths, f"{path.name}: empty checksum manifest")
    return paths


def corpus(stage):
    for name in ("README.md", "SHA256SUMS", "cases.py", "literal-wire.json", "run.py",
                 "specification.sha256"):
        shutil.copyfile(INDEPENDENT / name, stage / name)
    require((stage / "literal-wire.json").read_bytes()
            == (PACKET / "literal-wire.json").read_bytes(), "literal fixture copies differ")
    checksum_manifest(PACKET / "packet.sha256", PACKET)
    specs = checksum_manifest(stage / "specification.sha256", ENGINE)
    command([sys.executable, "-B", str(stage / "cases.py")], cwd=stage)
    vectors = checksum_manifest(stage / "SHA256SUMS", stage)
    materialized = {file.relative_to(stage).as_posix() for file in stage.rglob("*") if file.is_file()}
    require(materialized == vectors.keys() | {"SHA256SUMS"}, "unfrozen corpus file")
    cases = read_json(stage / "vectors/manifest.json")
    ids = [case["id"] for case in cases]
    require(len(ids) == len(set(ids)) == 81, "expected 81 distinct frozen vector IDs")
    spec = importlib.util.spec_from_file_location("independent_aot_runner", stage / "run.py")
    runner = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(runner)
    return specs, vectors, cases, runner


def independent_results(stdout, status, cases, runner):
    require(status == 0, f"independent vector runner exited {status}")
    lines = stdout.decode("utf-8").splitlines()
    require(len(lines) == len(cases) + 1 and lines[-1] == f"{len(cases)}/{len(cases)} passed",
            "independent vector summary differs")
    for case, line in zip(cases, lines[:-1]):
        prefix = f"PASS {case['id']} "
        require(line.startswith(prefix), f"missing expected independent verdict {case['id']}")
        actual = json.loads(line[len(prefix):], object_pairs_hook=runner.unique_object)
        expected = runner.expected_result(case)
        check_reply(actual, expected, case["id"], case["artifact_sha256"])
    return [case["id"] for case in cases]


def check_reply(actual, expected, name, artifact_sha256=None):
    require(isinstance(actual, dict)
            and all(not isinstance(value, (list, dict)) for value in actual.values()),
            f"{name}: expected a JSON object with scalar values")
    for key, value in expected.items():
        require(type(actual.get(key)) is type(value) and actual[key] == value,
                f"{name}: expected {key}={value!r}, got {actual.get(key)!r}")
    if "result" not in expected:
        require("result" not in actual, f"{name}: unexpected result")
    if "canonical_sha256" not in expected and "canonical_sha256" in actual:
        require(expected.get("executed") is True
                and actual["canonical_sha256"] == artifact_sha256,
                f"{name}: unexpected canonical artifact digest")


def build_args(name, target, target_dir):
    return [
        "cargo", "build", "--locked", "--no-default-features", "--target", target,
        "--target-dir", str(target_dir), "-p", PACKAGES[name], "--bin", name,
        "--message-format=json-render-diagnostics",
        *(["--features", "consensus"] if name == LOADER else []),
    ]


def build_closure(stdout, name):
    require(stdout, f"{name}: missing Cargo build output")
    messages = [json.loads(line) for line in stdout.splitlines()]
    require(messages[-1] == {"reason": "build-finished", "success": True},
            f"{name}: Cargo build did not finish successfully")
    closure = {}
    executables = []
    expected_features = VM_FEATURES if name == LOADER else set()
    for message in messages:
        if message["reason"] != "compiler-artifact":
            continue
        target = message["target"]
        package_name = message["package_id"].rsplit("#", 1)[-1].split("@", 1)[0]
        if re.fullmatch(r"\d+\.\d+\.\d+(?:[-+].*)?", package_name):
            package_name = Path(message["manifest_path"]).parent.name
        key = (message["package_id"], target["name"], tuple(target["kind"]))
        entry = {"package": package_name, "package_id": message["package_id"],
                 "target": target["name"], "kind": target["kind"], "features": message["features"]}
        require(key not in closure or closure[key] == entry,
                f"{name}: Cargo artifact has conflicting features for {key}")
        closure[key] = entry
        if target["kind"] == ["bin"] and target["name"] == name:
            require(set(message["features"]) == expected_features and message["executable"],
                    f"{name}: executable has unexpected effective features")
            executables.append(message["executable"])
    require(len(executables) == 1 and any(
        row["package"] == PACKAGES[name] and row["kind"] == ["lib"]
        and set(row["features"]) == expected_features
        for row in closure.values()
    ), f"{name}: missing expected Cargo binary or library")
    if name == LOADER:
        packages = {row["package"] for row in closure.values()}
        blocked = packages & BLOCKED
        require(not blocked, f"{name}: compiler or oracle in loader closure {sorted(blocked)}")
        require(any(row["package"] == "libm" and "force-soft-floats" in row["features"]
                    for row in closure.values()), f"{name}: missing software math provider")
    return list(closure.values()), Path(executables[0])


def witnesses(output, logs):
    observations = {}
    fixture = read_json(PACKET / "literal-wire.json")
    wire = bytes.fromhex(fixture["literal_wire_hex"])
    trailing = bytes.fromhex(fixture["trailing_byte_wire_hex"])
    ok = {"verdict": "ok", "executed": True, "result": fixture["literal_result"]}
    authority = {"verdict": "authority", "executed": False}

    def invoke(name, binary, args, cwd):
        record, result = process(logs, name, [output / binary, *args], cwd)
        observations[name] = record
        return result

    def reply(name, args, expected, work, artifact):
        reply = invoke(name, LOADER, args, work)
        require(reply.returncode == 0 and len(reply.stdout.splitlines()) == 1,
                f"{name}: loader did not return a verdict line")
        check_reply(json.loads(reply.stdout, object_pairs_hook=runner.unique_object),
                    expected, name, digest(artifact))

    def compile_source(name, work, data, context, expected_wire=None, failure=None, existing=False):
        work.mkdir()
        source = work / "input.utf16le"
        source.write_bytes(data)
        artifact = work / "output.aot"
        if existing:
            artifact.write_bytes(trailing)
        result = invoke(name, PRODUCER, [str(context), source.name, artifact.name], work)
        require(source.read_bytes() == data, f"{name}: producer rewrote source")
        if failure:
            require(result.returncode > 0 and not result.stdout and failure in result.stderr,
                    f"{name}: expected producer refusal {failure!r}")
            if existing:
                require(artifact.read_bytes() == trailing, f"{name}: producer rewrote destination")
            else:
                require(not artifact.exists(), f"{name}: producer published a refused source")
        else:
            require(result.returncode == 0 and len(result.stdout.splitlines()) == 1,
                    f"{name}: producer did not emit a binding")
            if expected_wire is not None:
                require(artifact.read_bytes() == expected_wire, f"{name}: producer wire differs")
            binding = json.loads(result.stdout, object_pairs_hook=runner.unique_object)
            expected = {
                "context": context, "source_utf16le_hex": data.hex(),
                "artifact_sha256": digest(artifact), "entry": 0,
                "verifier_profile": "IH-AOT-TRIAL-1",
            }
            require(isinstance(binding, dict) and binding.keys() == expected.keys(),
                    f"{name}: producer binding fields differ")
            check_reply(binding, expected, name)
        require(set(work.iterdir()) == ({source, artifact} if artifact.exists() else {source}),
                f"{name}: producer left unexpected files")
        return artifact

    with tempfile.TemporaryDirectory(prefix="ih-aot-pilot-", dir=logs.parent) as directory:
        stage = Path(directory)
        independent = stage / "independent"
        independent.mkdir()
        specs, vectors, cases, runner = corpus(independent)
        # The Python interpreter and frozen runner are keyed by the input/corpus
        # fingerprints. Use a relative script argument for stable replay records.
        record, completed = process(
            logs, "independent", [sys.executable, "-B", "run.py", output / LOADER],
            independent, timeout=900,
        )
        observations["independent"] = record
        ids = independent_results(completed.stdout, completed.returncode, cases, runner)

        literal = "1;".encode("utf-16-le")
        changed = "1;\r\n".encode("utf-16-le")
        long_source = ("1;" + " " * 4094).encode("utf-16-le")
        artifact = compile_source("produce-literal", stage / "literal", literal, 2, wire)
        require(digest(artifact) == fixture["artifact_sha256"], "literal wire digest differs")
        reply("load-produced", ["admit", artifact.name],
              {**ok, "canonical_sha256": fixture["artifact_sha256"]}, artifact.parent, artifact)
        require(artifact.read_bytes() == wire, "direct loader rewrote produced literal")

        mapped = compile_source("produce-mapped", stage / "mapped", changed, 1)
        mapped_bytes = mapped.read_bytes()
        alternative = compile_source("produce-alternate", stage / "alternate", literal, 1)
        require(digest(alternative) != digest(mapped), "different source spellings share identity")
        prefix = ["map", mapped.name, digest(mapped), "1", "0", changed.hex()]
        request = ["1", "0", "1"]
        reply("load-exact-source", [*prefix, "1", *request, changed.hex()], ok,
              mapped.parent, mapped)
        reply("refuse-unequal-source", [*prefix, "1", *request, literal.hex()], authority,
              mapped.parent, mapped)
        reply("refuse-ungranted-target", [*prefix, "", *request, changed.hex()], authority,
              mapped.parent, mapped)
        require(mapped.read_bytes() == mapped_bytes
                and set(mapped.parent.iterdir()) == {mapped, mapped.parent / "input.utf16le"},
                "mapped loader changed its working directory")

        capped = compile_source("produce-at-limit", stage / "at-limit", long_source, 2)
        capped_sha = digest(capped)
        reply("load-at-limit", ["admit", capped.name], {**ok, "canonical_sha256": capped_sha},
              capped.parent, capped)
        require(digest(capped) == capped_sha, "loader changed capped artifact")

        compile_source("refuse-over-limit", stage / "over-limit", long_source + b" \x00",
                       2, failure=b"source exceeds 4096")
        compile_source("refuse-odd-input", stage / "odd-input", b"1", 2,
                       failure=b"complete UTF-16LE code units")
        compile_source("refuse-strict-error", stage / "strict-error",
                       "with ({}) {}".encode("utf-16-le"), 2, failure=b"strict Script rejected")
        compile_source("refuse-unsupported-lowering", stage / "unsupported",
                       "128;".encode("utf-16-le"), 2, failure=b"unsupported strict Script lowering")
        compile_source("refuse-existing-output", stage / "existing", literal, 2,
                       failure=b"cannot publish new artifact", existing=True)

    return {"specifications": specs, "vectors": vectors, "case_ids": ids,
            "processes": observations}


def build_status(record, output, name, target, args):
    require(record["exit"] == 0 and record["args"] == args, f"{name}: Cargo build failed")
    for stream in ("stdout", "stderr"):
        require(record[f"{stream}_sha256"] == digest(output / f"{name}.{stream}"),
                f"{name}: Cargo {stream} digest changed")
    closure, executable = build_closure((output / f"{name}.stdout").read_bytes(), name)
    require(executable == Path(args[args.index("--target-dir") + 1]) / target / "debug" / name,
            f"{name}: unexpected Cargo output path {executable}")
    return closure, executable


def run(output):
    inputs = fingerprint(output)
    target = next(line.split(": ", 1)[1] for line in inputs["rustc"].splitlines()
                  if line.startswith("host: "))
    output.mkdir()
    builds = {}
    with tempfile.TemporaryDirectory(prefix="ih-aot-build-", dir=output) as directory:
        for name in PACKAGES:
            args = build_args(name, target, Path(directory) / name)
            record, _ = process(output, name, args, ENGINE, timeout=1800)
            closure, executable = build_status(record, output, name, target, args)
            shutil.copyfile(executable, output / name)
            (output / name).chmod(0o755)
            builds[name] = {**record, "closure": closure, "binary_sha256": digest(output / name)}
    observations = witnesses(output, output)
    require(inputs == fingerprint(output), "inputs changed during literal pilot")
    write_json(output / "observation.json", {
        "state": "provisional", "scope": "IH-AOT-TRIAL-1 literal pilot", "inputs": inputs,
        "target": target, "builds": builds, "observations": observations,
    })
    print(f"Recorded literal pilot and {len(observations['case_ids'])} independent vector verdicts")


def verify(output):
    record = read_json(output / "observation.json")
    require(record["state"] == "provisional" and record["scope"] == "IH-AOT-TRIAL-1 literal pilot"
            and record["inputs"] == fingerprint(output), "literal pilot baseline differs")
    require(record["builds"].keys() == PACKAGES.keys(), "literal pilot builds differ")
    target = next(line.split(": ", 1)[1] for line in record["inputs"]["rustc"].splitlines()
                  if line.startswith("host: "))
    require(record["target"] == target, "recorded target differs from toolchain host")
    for name in PACKAGES:
        build = record["builds"][name]
        require(build["binary_sha256"] == digest(output / name), f"{name}: binary digest changed")
        target_dir = Path(build["args"][build["args"].index("--target-dir") + 1])
        require(target_dir.parent.parent == output and target_dir.name == name,
                f"{name}: Cargo build directory differs")
        closure, _ = build_status(build, output, name, target, build_args(name, target, target_dir))
        require(build["closure"] == closure, f"{name}: Cargo feature closure changed")
    for name, observed in record["observations"]["processes"].items():
        require(re.fullmatch(r"[a-z0-9-]+", name), "invalid observation name")
        for stream in ("stdout", "stderr"):
            require(observed[f"{stream}_sha256"] == digest(output / f"{name}.{stream}"),
                    f"{name}: recorded {stream} digest changed")
    with tempfile.TemporaryDirectory(prefix="ih-aot-verify-") as directory:
        require(record["observations"] == witnesses(output, Path(directory)),
                "literal observations changed on replay")
    require(record["inputs"] == fingerprint(output), "inputs changed during literal pilot replay")
    print(f"Verified literal pilot and {len(record['observations']['case_ids'])} independent verdicts")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("run", "verify"))
    parser.add_argument("output", type=lambda path: Path(path).resolve())
    args = parser.parse_args()
    sys.dont_write_bytecode = True
    try:
        require(not args.output.is_relative_to(ROOT), "place observations outside the repository")
        load()
        (run if args.action == "run" else verify)(args.output)
    except (GateError, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        parser.exit(1, f"literal pilot: {error}\n")


if __name__ == "__main__":
    main()
