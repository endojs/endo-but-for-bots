import hashlib
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(sys.argv[1]).resolve()
command = [
    "rustup", "run", "1.91.1", "cargo", "test", "--offline", "--locked",
    "--no-default-features", "--tests", "--no-run", "--message-format=json",
    "--manifest-path", "gen/intrinsic-manifest-v19/Cargo.toml",
]
profile = dict(CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0")
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

with tempfile.TemporaryDirectory(prefix="v19-public-cargo-") as scratch:
    stage = Path(scratch).resolve()
    archives = root / "gen"
    stage_gen = stage / "gen"
    stage_gen.mkdir()
    for crate in sorted(archives.glob("intrinsic-manifest*")):
        shutil.copytree(crate, stage_gen / crate.name)
    unit = stage_gen / "intrinsic-manifest-v19"
    extra_checks = sorted((unit / "check").glob("adv-*.rs"))
    with (unit / "Cargo.toml").open("a") as manifest:
        for path in extra_checks:
            manifest.write(f'\n[[test]]\nname = "{path.stem}"\npath = "check/{path.name}"\n')
    result = subprocess.run(command, cwd=stage, check=True, text=True, stdout=subprocess.PIPE,
                            env={**os.environ, **profile, "CARGO_TARGET_DIR": str(stage / "target")})
    inputs = {}
    artifacts = []
    for line in result.stdout.splitlines():
        row = json.loads(line)
        if row.get("reason") != "compiler-artifact":
            continue
        path = Path(row["manifest_path"]).parent
        if path != unit and unit.parent not in path.parents:
            raise RuntimeError(f"unexpected dependency path: {path}")
        original = archives / path.name
        inputs[path.name] = {
            name: digest(original / name) for name in
            ["Cargo.toml", "Cargo.lock", "compiler.txt", "src/lib.rs", "check/inputs.sha256"]
        }
        for check in sorted((path / "check").glob("*.rs")):
            inputs[path.name][str(check.relative_to(path))] = digest(check)
        if row.get("executable"):
            binary = Path(row["executable"])
            outcome = subprocess.check_output([binary, "--test-threads=1"], text=True)
            artifacts.append({
                "target": row["target"]["name"], "features": row["features"],
                "sha256": digest(binary),
                "tests": [line for line in outcome.splitlines() if line.startswith("test ")],
            })
    if not artifacts:
        raise RuntimeError("no public test artifact built")
    print(json.dumps({
        "scope": "Standalone public Rust metadata checks registered in an isolated manifest",
        "toolchain": subprocess.check_output(
            ["rustup", "run", "1.91.1", "rustc", "-vV"], text=True).strip(),
        "command": command, "env": profile, "artifacts": artifacts, "inputs": inputs,
        "staged_manifest_sha256": digest(unit / "Cargo.toml"),
    }, indent=2))
