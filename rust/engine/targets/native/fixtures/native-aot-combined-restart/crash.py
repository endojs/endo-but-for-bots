#!/usr/bin/env python3
"""Interrupt the two-input SQLite transaction on either side of its real COMMIT."""

import os
from pathlib import Path
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
trial = runpy.run_path(str(HERE / "run.py"))
group = runpy.run_path(str(HERE / "grouped.py"))


def check_branch(directory, consumer, atoms, binding, expected, branch):
    def run(db, begin, end, mode=()):
        rows, _ = trial["consume"](consumer, db, atoms, branch, begin, end, binding, mode=mode)
        return rows

    reference = directory / f"{branch}-control.sqlite"
    seed = run(reference, 0, 1)
    settled = run(reference, 1, 3, ("grouped",))
    group_state = trial["state"](reference)
    suffix = run(reference, 3, 6)
    final_state = trial["state"](reference)
    groups = [
        expected["seed"], expected["prefix"] + expected[branch],
        expected[f"finish{branch.capitalize()}"], expected["observe"], expected["mappedReopen"],
    ]
    for phase, status in (("before", 81), ("after", 82)):
        db = directory / f"{branch}-{phase}.sqlite"
        assert run(db, 0, 1) == seed
        predecessor = group["read_tables"](db)
        initial_batch = group["check_outbox"](predecessor[1], 1, groups[:1])
        result = subprocess.run(
            [consumer, db, atoms, branch, "1", "3", binding, "grouped"],
            env={**os.environ, "IH_COMBINED_COMMIT_EXIT": phase},
            text=True, capture_output=True, timeout=60,
        )
        assert result.returncode == status, (result.returncode, result.stdout, result.stderr)
        if phase == "before":
            assert group["read_tables"](db) == predecessor
            assert run(db, 1, 1) == []
            assert run(db, 1, 3, ("grouped",)) == settled
        assert run(db, 3, 3) == []
        assert trial["state"](db) == group_state
        committed = group["check_outbox"](group["read_tables"](db)[1], 3, groups[:2])
        assert committed[:1] == initial_batch
        assert run(db, 3, 6) == suffix
        assert run(db, 6, 6) == []
        assert trial["state"](db) == final_state
        final = group["check_outbox"](group["read_tables"](db)[1], 6, groups)
        assert final[:2] == committed
        print(f"{branch} exit {phase} COMMIT recovered successfully", flush=True)


def main():
    common = trial["COMMON"]
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart",
        trial["NATIVE_FEATURE"] + ",publication-test-hooks",
    )
    with tempfile.TemporaryDirectory(prefix="ih-combined-crash-") as name:
        directory = Path(name)
        atoms = directory / "atoms"
        atoms.mkdir()
        binding = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        expected = trial["frozen_json"]("combined-expected.json")
        for branch in ("fulfill", "reject"):
            check_branch(directory, consumer, atoms, binding, expected, branch)


if __name__ == "__main__":
    main()
