#!/usr/bin/env python3
"""Observe when the eager indexed consumer requires an unrelated, granted artifact."""

import os
from pathlib import Path
import runpy
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
fixture = runpy.run_path(str(HERE / "run.py"))
trial = fixture["trial"]


def main():
    common = trial["COMMON"]
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"],
    )
    with tempfile.TemporaryDirectory(prefix="ih-indexed-cold-catalog-") as name:
        directory = Path(name)
        atoms = directory / "atoms"
        atoms.mkdir()
        inputs = trial["frozen_json"]("combined-inputs.json")
        binding = trial["prepare"](atoms, producer, inputs)
        mode = ("indexed", fixture["prepare_map"](atoms, producer))
        database = directory / "suspended.sqlite"

        def run(begin, end):
            return trial["consume"](consumer, database, atoms, "fulfill", begin, end, binding, mode=mode)

        seeded, _ = run(0, 1)
        assert seeded[0]["effects"] == trial["frozen_json"]("combined-expected.json")["seed"]
        assert run(1, 1)[0] == []
        head = fixture["read_tables"](database)
        probe = atoms / "homeProbe.aot"
        original = probe.read_bytes()
        for condition in ("missing", "substituted"):
            if condition == "missing":
                probe.unlink()
                expected = f"open {probe}:"
            else:
                probe.write_bytes((atoms / "child.aot").read_bytes())
                expected = "trusted artifact identity"
            attempt = subprocess.run(
                [consumer, database, atoms, "fulfill", "1", "1", binding, *mode],
                text=True, capture_output=True, env={**os.environ, "RUST_MIN_STACK": "33554432"},
            )
            assert attempt.returncode != 0 and expected in attempt.stderr, attempt
            assert "validated combined frontier=" not in attempt.stdout
            assert fixture["read_tables"](database) == head
            print(f"{condition} granted probe refused before attachment on an empty reopen")
            probe.write_bytes(original)
            assert run(1, 1)[0] == []
            assert fixture["read_tables"](database) == head
        rows, _ = run(1, 6)
        assert rows[-1]["name"] == "mappedReopen" and rows[-1]["effects"] == [[7, 1]]


if __name__ == "__main__":
    main()
