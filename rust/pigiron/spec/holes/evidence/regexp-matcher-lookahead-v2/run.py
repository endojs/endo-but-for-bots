#!/usr/bin/env python3
"""Run native, safe reservation-failure checks in temporary Cargo crates."""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
DEFAULT_GRAPH = HERE.parents[3]
V2 = "regexp-matcher-lookahead-v2"
MUTANTS = {
    "219e67dc83b434b1": ("first_nodes", {"first_nodes"}),
    "569327ace251ff5f": ("first_members", {"first_members", "later_members"}),
    "e578bf99b175b951": ("first_input_chars", {"first_input_chars"}),
    "de1e74b96800b022": ("first_captures", {"first_captures"}),
}
SITES = {
    "NODES_LINE": "reserve(&mut nodes,",
    "MEMBERS_LINE": "reserve(&mut owned,",
    "CHARS_LINE": "reserve(&mut chars,",
    "CAPTURES_LINE": "reserve(&mut captures,",
    "STACK_LINE": "reserve(stack,",
}

def instrument(source):
    signature = "fn reserve<T>(items: &mut Vec<T>, additional: usize) -> Result<(), Error> {"
    assert source.count(signature) == 1
    source = source.replace(
        signature,
        "#[track_caller]\n" + signature + """
    #[cfg(test)]
    let additional = allocation_probe::additional_at(
        std::panic::Location::caller().line(),
        additional,
    );""",
    )
    for constant, marker in SITES.items():
        lines = [number for number, line in enumerate(source.splitlines(), 1)
                 if marker in line]
        assert len(lines) == 1, marker
        source += f"\n#[cfg(test)]\nconst {constant}: u32 = {lines[0]};\n"
    return source + (HERE / "probe.rs").read_text()

def mutate(source, entry):
    lines = source.splitlines(keepends=True)
    index = entry["line"] - 1
    old = lines[index]
    assert "if " in old and "== 0" in old and old.count(entry["original"]) == 1
    lines[index] = old.replace(entry["original"], entry["replacement"])
    return "".join(lines)

def main():
    graph = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_GRAPH
    original = graph / "gen" / V2
    source = (original / "src/lib.rs").read_text()
    entries = {entry["id"]: entry for entry in
               json.loads((HERE / "mutations.json").read_text())["mutants"]}
    with tempfile.TemporaryDirectory(prefix="native-allocation-probe-") as temp:
        root = Path(temp)
        for name in ("regexp-matcher", V2):
            shutil.copytree(graph / "gen" / name, root / name,
                            ignore=shutil.ignore_patterns("target"))
        package = root / V2
        manifest = package / "Cargo.toml"
        settings = manifest.read_text()
        assert settings.count("[lib]\ntest = false") == 1
        manifest.write_text(settings.replace("[lib]\ntest = false", "[lib]\ntest = true"))

        for mutant_id in (None, *MUTANTS):
            code = source if mutant_id is None else mutate(source, entries[mutant_id])
            (package / "src/lib.rs").write_text(instrument(code))
            result = subprocess.run(
                ["rustup", "run", "1.91.1", "cargo", "test", "--locked", "--offline", "--lib", "--", "--test-threads=1"],
                cwd=package, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT
            )
            output = result.stdout.replace(str(root), "<isolated-crates>")
            output = re.sub(r"(?<=') \(\d+\)(?= panicked)", "", output)
            print(f"=== {mutant_id or 'original'} ===\n{output}", flush=True)
            verdicts = dict(re.findall(r"test allocation_probe::(\w+) \.\.\. (ok|FAILED)", result.stdout))
            assert len(verdicts) == 6, verdicts
            failures = {name for name, verdict in verdicts.items() if verdict == "FAILED"}
            if mutant_id is None:
                assert result.returncode == 0 and not failures
            else:
                primary, expected_failures = MUTANTS[mutant_id]
                assert result.returncode == 101 and failures == expected_failures
                assert f"allocation_probe::{primary}' panicked" in output
        print("Original passed all six probes. Each of four isolated mutants failed its reservation probe.")

if __name__ == "__main__":
    main()
