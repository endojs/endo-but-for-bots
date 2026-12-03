"""Rebuild and execute the featureless public checks in an isolated Cargo tree."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(sys.argv[1]).resolve()
UNIT = "bigint-representation"
DEP = "bigint-arithmetic"
CARGO = ["rustup", "run", "1.91.1", "cargo"]
ENV = {key: value for key, value in os.environ.items()
       if not key.startswith(("CARGO_", "RUST"))}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def output(args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, env=ENV, text=True).strip()


files = [
    f"gen/{unit}/{name}"
    for unit in (UNIT, DEP)
    for name in ("Cargo.toml", "Cargo.lock", "compiler.txt", "src/lib.rs", "check/inputs.sha256")
] + [
    f"gen/{UNIT}/check/{name}.rs"
    for name in ("checks", "adv-wide-and-logical", "adv-wide-bounded-work")
] + [
    f"gen/{DEP}/lock.json", f"spec/nodes/{UNIT}.md", f"spec/nodes/{DEP}.md",
    "targets/rust/runner.ts",
]
prefix = ["node", ".specgraph/workflow/tools/specgraph.ts", "--root", str(ROOT)]
dependency_lock = json.loads((ROOT / f"gen/{DEP}/lock.json").read_text())
for name, digest in dependency_lock["files"].items():
    assert sha(ROOT / f"gen/{DEP}/{name}") == digest, name
stamps = {}
for unit in (DEP, UNIT):
    stamp = (ROOT / f"gen/{unit}/check/inputs.sha256").read_text().strip()
    assert stamp == output([*prefix, "rust-inputs", unit]), unit
    stamps[unit] = stamp
for command, file in (("rust-manifest", "Cargo.toml"), ("rust-lockfile", "Cargo.lock")):
    assert output([*prefix, command, UNIT]) == (ROOT / f"gen/{UNIT}/{file}").read_text().strip()

receipt = {
    "rustc": output(["rustup", "run", "1.91.1", "rustc", "-vV"]),
    "cargo": output([*CARGO, "-V"]),
    "inputSha256": {name: sha(ROOT / name) for name in files},
    "graphDependency": {
        "consumer": UNIT,
        "predecessor": DEP,
        "predecessorNodeHash": dependency_lock["nodeHash"],
        "inputStamps": stamps,
        "canonicalCargoFilesMatched": ["Cargo.toml", "Cargo.lock"],
    },
    "artifacts": [],
}

with tempfile.TemporaryDirectory(prefix="cargo-", dir=Path(__file__).resolve().parent) as scratch:
    root = Path(scratch)
    for unit in (UNIT, DEP):
        source = ROOT / "gen" / unit
        for name in ("Cargo.toml", "Cargo.lock", "src/lib.rs"):
            destination = root / unit / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / name, destination)
    package = root / UNIT
    (package / "check").mkdir()
    names = ("checks", "adv-wide-and-logical", "adv-wide-bounded-work")
    for name in names:
        shutil.copyfile(ROOT / f"gen/{UNIT}/check/{name}.rs", package / f"check/{name}.rs")
    manifest = package / "Cargo.toml"
    with manifest.open("a") as out:
        for name in names[1:]:
            out.write(f'\n[[test]]\nname = "{name}"\npath = "check/{name}.rs"\n')
    receipt["isolatedManifestSha256"] = sha(manifest)
    for profile, group in (([], names[:2]), (["--profile", "specgraph-wide"], names[2:])):
        if profile:
            with manifest.open("a") as out:
                out.write('\n[profile.specgraph-wide]\ninherits = "dev"\nopt-level = 2\n'
                          "debug-assertions = false\noverflow-checks = true\n")
            receipt["wideManifestSha256"] = sha(manifest)
        command = [*CARGO, "test", *profile]
        for name in group:
            command.extend(("--test", name))
        command.extend(("--no-run", "--message-format=json", "--frozen"))
        for line in output(command, package).splitlines():
            artifact = json.loads(line)
            if artifact["reason"] != "compiler-artifact" or not artifact.get("executable"):
                continue
            target = artifact["target"]["name"]
            assert target in group and artifact["features"] == [], artifact
            binary = Path(artifact["executable"])
            tests = [line.removesuffix(": test") for line in output([str(binary), "--list"], package).splitlines()
                     if line.endswith(": test")]
            results = {}
            for test in tests:
                result = output([str(binary), "--exact", test, "--test-threads", "1"], package)
                assert f"test {test} ... ok" in result and "test result: ok. 1 passed;" in result
                results[test] = "pass"
            receipt["artifacts"].append({"target": target, "features": artifact["features"],
                                         "command": command, "sha256": sha(binary), "tests": results})
assert sorted(len(artifact["tests"]) for artifact in receipt["artifacts"]) == [1, 2, 8]
print(json.dumps(receipt, indent=2))
