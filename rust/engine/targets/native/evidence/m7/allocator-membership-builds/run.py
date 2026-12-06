#!/usr/bin/env python3
"""Compare debug and release SQLite free-membership queries on the same history."""

import argparse
import hashlib
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


def fingerprint(path):
    with path.open("rb") as binary:
        return hashlib.file_digest(binary, "sha256").hexdigest()


def compare_size(pruning, directory, size, binaries, atoms, bindings):
    trial = pruning["trial"]
    combined, closure, objects, maintenance = bindings
    mode = ("pruning-closure", closure, str(size), "objects", objects, "maintenance", maintenance)

    def deliver(binary, database, begin, end):
        return trial["consume"](binary, database, atoms, "fulfill", begin, end, combined, mode=mode)

    seed = directory / f"seed-{size}.sqlite"
    assert deliver(binaries["debug"], seed, 0, 0)[0] == []
    with pruning["reader"](seed) as conn:
        assert pruning["header"](conn)[3:] == (size, size)
    predecessor, _ = pruning["checkpoint"](seed, 0, [], [])
    rows_by_build = {}
    for label, binary in binaries.items():
        working = directory / f"working-{size}-{label}.sqlite"
        pruning["copy_closed"](seed, working)
        chain, effects, receipts = [predecessor], [], []
        for frontier in range(1, 7):
            print(f"population={size} build={label} frontier={frontier}", flush=True)
            rows, report = deliver(binary, working, frontier - 1, frontier)
            row, = rows
            receipts.append(row)
            effects.append(row["effects"])
            head, _ = pruning["checkpoint"](working, frontier, chain, effects)
            chain.append(head)
            if frontier in (3, 5):
                trace = pruning["ALLOCATOR_TRACE"].findall(report)
                assert [match[1] for match in trace] == ["attach", "guest", "publish", "cold"]
                assert all(int(match[0]) == frontier for match in trace)
                assert [int(match[4]) for match in trace] == [0, 1, 0, 1]
        rows_by_build[label] = receipts
        working.unlink()
    assert rows_by_build["debug"] == rows_by_build["release"]
    assert [row["name"] for row in rows_by_build["debug"]] == [
        "closureClear", "closurePruneCollect", "closurePruneObserve", "closurePruneNotify",
        "closurePruneReobserve", "closurePruneNotify",
    ]
    seed.unlink()
    print(f"Matched all six receipts and verified frontiers 0 through 6 at population {size}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[7])
    parser.add_argument("--sizes", nargs="+", type=int, choices=(1024, 1_000_000),
                        default=(1024, 1_000_000))
    args = parser.parse_args()
    repo = args.repo.resolve()
    fixtures = repo / "rust/engine/targets/native/fixtures"
    objects = fixtures / "native-aot-indexed-closure-objects"
    sys.path.insert(0, str(objects))
    pruning = runpy.run_path(str(objects / "pruning.py"))
    trial, closure = pruning["trial"], pruning["closure"]
    common = trial["COMMON"]
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
    print(f"revision={revision}", flush=True)
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    features = trial["NATIVE_FEATURE"] + ",publication-test-hooks"
    binaries = {
        label: common["build"](repo, trial["SQLITE"], "ih_aot_combined_restart", features, *profile)
        for label, profile in (("debug", ()), ("release", ("--release",)))
    }
    for label, binary in {"producer": producer, **binaries}.items():
        print(f"{label} sha256={fingerprint(Path(binary))}", flush=True)
    with tempfile.TemporaryDirectory(prefix="ih-allocator-membership-builds-") as temp:
        directory = Path(temp)
        atoms = directory / "atoms"
        atoms.mkdir()
        bindings = (
            trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json")),
            closure["prepare"](atoms, producer),
            closure["prepare"](atoms, producer, fixture=objects,
                               drivers=("closureObjectFill62", "closureObjectFill64"),
                               binding_file="indexed-closure-object-bindings.bin"),
            pruning["prepare_maintenance"](atoms, producer),
        )
        print(f"verified binding digests={bindings}", flush=True)
        for size in dict.fromkeys(args.sizes):
            compare_size(pruning, directory, size, binaries, atoms, bindings)


if __name__ == "__main__":
    main()
