"""Check the release artifacts used by the clean M4R1 mark experiment."""

import json
from pathlib import Path
import sys


def executable(cargo_log, source):
    expected = {
        "ironhorse_vm": ("rust/engine/ironhorse-vm/src/lib.rs", {"consensus"}),
        "ironhorse_snapshot": ("rust/engine/ironhorse-snapshot/src/lib.rs", set()),
        "ironhorse_store_sqlite": ("rust/endo/ironhorse-store-sqlite/src/lib.rs", set()),
        "endo": ("rust/endo/src/lib.rs", {"native-delivery"}),
        "ironhorse_clean_mark": ("rust/endo/tests/ironhorse_clean_mark.rs", {"native-delivery"}),
    }
    seen = set()
    records = [json.loads(line) for line in cargo_log.read_text().splitlines()]
    if not records or records[-1] != {"reason": "build-finished", "success": True}:
        raise ValueError("incomplete native build")
    binary = None
    for record in records:
        if record["reason"] != "compiler-artifact":
            continue
        target = record["target"]
        name = target["name"]
        if name not in expected:
            continue
        if name in seen:
            raise ValueError(f"duplicate {name} artifact")
        seen.add(name)
        path, required = expected[name]
        test = name == "ironhorse_clean_mark"
        profile = record["profile"]
        if (
            Path(target["src_path"]) != source / path
            or target["kind"] != (["test"] if test else ["lib"])
            or profile["test"] is not test
            or profile["opt_level"] != "3"
            or profile["debug_assertions"]
            or not profile["overflow_checks"]
            or not required.issubset(record["features"])
            or "publication-test-hooks" in record["features"]
        ):
            raise ValueError(f"unexpected {name} artifact")
        if test:
            binary = record["executable"]
    missing = expected.keys() - seen
    if missing or not binary:
        raise ValueError(f"missing native artifacts: {sorted(missing)}")
    return binary


if __name__ == "__main__":
    print(executable(Path(sys.argv[1]), Path(sys.argv[2])))
