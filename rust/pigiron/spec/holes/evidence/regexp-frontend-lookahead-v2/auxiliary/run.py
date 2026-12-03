#!/usr/bin/env python3
"""Run safe structural and controlled-capacity probes in isolated Cargo crates."""

import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
UNIT = "regexp-frontend-lookahead-v2"
DEPENDENCIES = ("regexp-frontend", "regexp-matcher", "regexp-matcher-lookahead-v2")
EXPECTED = {
    None: set(),
    "S10": {"decimal_reference_saturates_at_source_limit_plus_one"},
    "S42": {"zero_fuel_does_not_reach_reservation", "charged_projection_reports_allocation_before_push"},
    "S43": {"charged_projection_reports_allocation_before_push"},
    "S44": {"charged_projection_reports_allocation_before_push"},
    "S58": {"charged_projection_reports_allocation_before_push"},
}


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"expected one occurrence of {old!r}")
    return source.replace(old, new)


def instrument(source):
    marker = "                return Ok(Escape::Reference(digits));"
    source = replace_once(
        source, marker,
        "                #[cfg(test)]\n"
        "                auxiliary_probe::record_saturation(digits.value);\n" + marker,
    )
    marker = "    values.push(value);"
    source = replace_once(
        source, marker,
        "    #[cfg(test)]\n"
        "    let before = values.capacity();\n" + marker + "\n"
        "    #[cfg(test)]\n"
        "    auxiliary_probe::after_push(before, values.capacity());",
    )
    source, count = re.subn(
        r"(reserve_exact)\((capacity - values.len\(\)|self.terms.len\(\))\)",
        r"\1(auxiliary_probe::reservation_size(\2))",
        source,
    )
    if count not in (1, 2):
        raise ValueError(f"expected one growth site and optionally one eager site, found {count}")
    return source + (HERE / "probe.rs").read_text()


def verify_pins(graph):
    pins = json.loads((HERE / "pins.json").read_text())
    for path, digest in pins["graphFiles"].items():
        assert hashlib.sha256((graph / path).read_bytes()).hexdigest() == digest, path
    for path, digest in pins["runnerFiles"].items():
        assert hashlib.sha256((HERE / path).read_bytes()).hexdigest() == digest, path


def main():
    graph = Path(sys.argv[1]).resolve()
    verify_pins(graph)
    original = graph / "gen" / UNIT
    source = (original / "src/lib.rs").read_text()
    entries = {entry["id"]: entry for entry in json.loads((HERE / "extra.json").read_text())}
    with tempfile.TemporaryDirectory(prefix="native-frontend-allocation-probe-") as temp:
        root = Path(temp).resolve()
        for name in (*DEPENDENCIES, UNIT):
            shutil.copytree(graph / "gen" / name, root / name,
                            ignore=shutil.ignore_patterns("target"))
        package = root / UNIT
        manifest = package / "Cargo.toml"
        manifest.write_text(replace_once(manifest.read_text(), "[lib]\ntest = false", "[lib]\ntest = true"))

        for mutant_id, expected_failures in EXPECTED.items():
            if mutant_id is None:
                code = source
            else:
                entry = entries[mutant_id]
                assert entry["file"] == "src/lib.rs"
                code = replace_once(source, entry["find"], entry["replace"])
            (package / "src/lib.rs").write_text(instrument(code))
            result = subprocess.run(
                ["rustup", "run", "1.91.1", "cargo", "test", "--locked", "--offline",
                 "--lib", "--", "--test-threads=1"],
                cwd=package, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                timeout=30,
            )
            output = result.stdout.replace(str(root), "<isolated-crates>")
            output = re.sub(r"(?<=') \(\d+\)(?= panicked)", "", output)
            print(f"=== {mutant_id or 'original'} ===\n{output}", flush=True)
            verdicts = dict(re.findall(r"test auxiliary_probe::(\w+) \.\.\. (ok|FAILED)", output))
            assert len(verdicts) == 4, verdicts
            failures = {name for name, verdict in verdicts.items() if verdict == "FAILED"}
            assert result.returncode == (101 if expected_failures else 0)
            assert failures == expected_failures, (mutant_id, failures)
        print("Auxiliary only: original passed four probes; all five exact mutants distinguished.")


if __name__ == "__main__":
    main()
