"""Replay the independent runtime and downstream compile probes against paired sources."""

import json
import subprocess
import tempfile
from pathlib import Path

EVIDENCE = Path(__file__).resolve().parent
UNIT = EVIDENCE.parents[3] / "gen" / "switch-plan"
RUSTC = ["rustup", "run", "1.91.1", "rustc", "--edition=2024"]
WIDE_PROFILE = ["-Copt-level=2", "-Cdebug-assertions=no", "-Coverflow-checks=yes"]
EXPECTED_KILLS = {
    "S06": {
        "reports_second_default_past_the_small_index_boundary",
        "keeps_full_width_mixed_addresses",
    },
    "S07": {"keeps_full_width_mixed_addresses"},
    "S08": {
        "reports_second_default_past_the_small_index_boundary",
        "keeps_full_width_mixed_addresses",
    },
    "S18": {"keeps_full_width_mixed_addresses"},
    "S19": {"keeps_full_width_mixed_addresses"},
    "S20": {"keeps_full_width_mixed_addresses"},
    "S24": {"keeps_full_width_mixed_addresses"},
    "S26": {"keeps_full_width_mixed_addresses"},
    "S35": {"keeps_full_width_mixed_addresses"},
    "S40": {"keeps_full_width_mixed_addresses"},
    "S44": {"keeps_full_width_mixed_addresses"},
    "S46": {
        "keeps_full_width_mixed_addresses",
        "each_owned_plan_can_be_borrowed_repeatedly_after_its_input_drops",
    },
}
TEST_NAMES = sorted(set().union(*EXPECTED_KILLS.values()))
RESOURCE_VARIANTS = ["S12", "S13", "S14", "S15", "S16", "S43"]


def run(args, expected_status=0):
    result = subprocess.run(
        args, capture_output=True, text=True, timeout=30, check=False
    )
    print(result.stdout + result.stderr, end="")
    print(f"exit status: {result.returncode}")
    if result.returncode != expected_status:
        raise SystemExit(f"Expected exit status {expected_status} for {args}")
    return result.stdout + result.stderr


def mutated_source(source, mutant):
    assert mutant["file"] == "src/lib.rs"
    assert source.count(mutant["find"]) == 1
    return source.replace(mutant["find"], mutant["replace"], 1)


def replay_resources(root, source, mutants):
    print("\n=== Bounded-memory assertions on the pinned compiler ===")
    for label in ["pigiron", *(f"m-{variant}" for variant in RESOURCE_VARIANTS)]:
        path = root / label / "gen" / "switch-plan" / "src" / "lib.rs"
        path.parent.mkdir(parents=True)
        text = source if label == "pigiron" else mutated_source(source, mutants[label[2:]])
        path.write_text(text)
    run([
        "rustup", "run", "1.91.1", "sh",
        str(EVIDENCE / "independent-resources" / "run.sh"), str(root),
    ])


def replay(root):
    source = (UNIT / "src" / "lib.rs").read_text()
    mutants = {
        mutant["id"]: mutant
        for mutant in json.loads((EVIDENCE / "semantic-mutants.json").read_text())
    }
    for label in ["original", *EXPECTED_KILLS, "S45"]:
        print(f"\n=== {label} ===")
        variant = root / label
        variant.mkdir()
        text = source if label == "original" else mutated_source(source, mutants[label])

        lib_source = variant / "lib.rs"
        lib_source.write_text(text)
        library = variant / "libpigiron_switch_plan.rlib"
        run(RUSTC + WIDE_PROFILE + [
            "--crate-name", "pigiron_switch_plan", "--crate-type=lib",
            str(lib_source), "-o", str(library),
        ])
        extern = ["--extern", f"pigiron_switch_plan={library}"]

        if label in {"original", "S45"}:
            print("Downstream exhaustive match compilation")
            diagnostic = run(
                RUSTC + extern + [
                    str(EVIDENCE / "step-contract.rs"), "-o", str(variant / "contract"),
                ],
                expected_status=1 if label == "S45" else 0,
            )
            if label == "S45":
                assert "error[E0004]" in diagnostic and "Step::Extension" in diagnostic
                continue

        print("Independent wide assertions")
        binary = variant / "wide"
        run(RUSTC + WIDE_PROFILE + extern + [
            "--test", str(EVIDENCE / "adv-wide-switch-plan.rs"), "-o", str(binary),
        ])
        for test in TEST_NAMES:
            killed = test in EXPECTED_KILLS.get(label, set())
            output = run(
                [str(binary), "--exact", test, "--test-threads", "1"],
                expected_status=101 if killed else 0,
            )
            if killed:
                assert f"test {test} ... FAILED" in output
                assert 'Error: "specgraph assertion"' in output and "panicked at" not in output
            else:
                assert f"test {test} ... ok" in output


    replay_resources(root, source, mutants)


with tempfile.TemporaryDirectory(prefix="switch-plan-pairs-") as directory:
    replay(Path(directory))
