"""Replay the independent WASI and host-byte-order controls on the exact edits."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
graph = Path(sys.argv[1]).resolve()
unit = "bigint-representation"
edits = {edit["id"]: edit for edit in json.loads((here / "semantic-mutants.json").read_text())}
cargo = ["cargo", "+1.91.1"]


def exercise(lane, mutant):
    with tempfile.TemporaryDirectory(prefix=f"{lane}-", dir=here) as scratch:
        root = Path(scratch)
        for name in (unit, "bigint-arithmetic"):
            files = ("src/lib.rs", "Cargo.toml", "Cargo.lock", "check/checks.rs")
            for file in files:
                destination = root / name / file
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(graph / "gen" / name / file, destination)
        crate = root / unit
        if mutant:
            edit = edits[mutant]
            source = crate / edit["file"]
            content = source.read_text()
            assert content.count(edit["find"]) == 1
            source.write_text(content.replace(edit["find"], edit["replace"], 1))
        target = root / "target"
        flags = ["--offline", "--locked", "--target-dir", str(target)]
        if lane == "wasm32":
            subprocess.run([*cargo, "test", *flags, "--target", "wasm32-wasip1",
                            "--test", "checks", "--no-run"], cwd=crate, check=True, timeout=30)
            (art,) = (target / "wasm32-wasip1/debug/deps").glob("checks-*.wasm")
            command = ["node", "--no-warnings", str(here / "run-wasi.mjs"), str(art),
                       "--exact", "export_width_uses_logical_u64_and_checks_shape_first"]
            diagnostic = 'Error: "specgraph assertion"'
        else:
            command = [*cargo, "clippy", *flags, "--lib", "--", "-D", "clippy::host_endian_bytes"]
            diagnostic = {"S41": "u32::from_ne_bytes", "S45": "u32::to_ne_bytes"}.get(mutant)
        result = subprocess.run(command, cwd=crate, timeout=30, capture_output=True, text=True)
        assert result.returncode == (101 if mutant else 0), result.stdout + result.stderr
        if mutant:
            assert diagnostic in result.stdout + result.stderr, result.stdout + result.stderr
            if lane == "endian-lint":
                assert "requested on the command line with `-D clippy::host-endian-bytes`" in result.stderr
            else:
                assert "test result: FAILED. 0 passed; 1 failed;" in result.stdout
        print(lane, mutant or "baseline", result.returncode, diagnostic if mutant else "")


for lane, mutants in (("wasm32", ("S26",)), ("endian-lint", ("S41", "S45"))):
    for variant in (None, *mutants):
        exercise(lane, variant)
