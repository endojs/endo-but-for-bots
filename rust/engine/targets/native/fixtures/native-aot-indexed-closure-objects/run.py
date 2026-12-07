#!/usr/bin/env python3
"""Run the retained-child-closure wake with distinct objects at M4 scales."""

import argparse
from functools import partial
import json
from pathlib import Path
import runpy
import tempfile

from store_shape import check_store

HERE = Path(__file__).resolve().parent
closure = runpy.run_path(str(HERE.parent / "native-aot-indexed-closure" / "run.py"))
trial = closure["trial"]
FILL_DRIVERS = ("closureObjectFill62", "closureObjectFill64")
SIZES = (1024, 1_000_000)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=int, choices=SIZES, nargs="+", default=SIZES)
    args = parser.parse_args()
    expected = json.loads((HERE / "expected.json").read_text())
    assert tuple(expected["sizes"]) == SIZES
    assert (expected["selected_key"], expected["cold_object_key"]) == (1, 2)
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"],
    )
    with tempfile.TemporaryDirectory(prefix="ih-indexed-closure-objects-") as name:
        directory = Path(name)
        atoms = directory / "atoms"
        atoms.mkdir()
        combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        binding = closure["prepare"](atoms, producer)
        object_binding = closure["prepare"](
            atoms, producer, fixture=HERE, drivers=FILL_DRIVERS,
            binding_file="indexed-closure-object-bindings.bin",
        )
        results = [
            closure["check_size"](
                directory, consumer, atoms, combined, binding, expected, size,
                object_binding=object_binding, store_check=partial(check_store, sparse_wake=True),
            )
            for size in dict.fromkeys(args.sizes)
        ]
        assert all(rows == results[0] for rows in results[1:]), results


if __name__ == "__main__":
    main()
