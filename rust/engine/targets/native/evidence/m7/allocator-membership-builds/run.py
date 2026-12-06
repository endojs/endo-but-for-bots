#!/usr/bin/env python3
"""Compare SQLite free-membership queries on the same closed history."""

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
    first, second = binaries
    assert deliver(binaries[first], seed, 0, 0)[0] == []
    with pruning["reader"](seed) as conn:
        assert pruning["header"](conn)[3:] == (size, size)
    predecessor, _ = pruning["checkpoint"](seed, 0, [], [])
    rows_by_build = {}
    traces_by_build = {}
    transactions_by_build = {}
    direct_path = None
    for label, binary in binaries.items():
        working = directory / f"working-{size}-{label}.sqlite"
        pruning["copy_closed"](seed, working)
        if label == second:
            seed.unlink()
        chain, effects, receipts = [predecessor], [], []
        traces = {}
        transactions = []
        for frontier in range(1, 7):
            print(f"population={size} build={label} frontier={frontier}", flush=True)
            rows, report = deliver(binary, working, frontier - 1, frontier)
            row, = rows
            receipts.append(row)
            effects.append(row["effects"])
            head, transaction = pruning["checkpoint"](working, frontier, chain, effects)
            chain.append(head)
            transactions.append(transaction)
            if frontier in (3, 5):
                trace = pruning["ALLOCATOR_TRACE"].findall(report)
                assert [match[1] for match in trace] == ["attach", "guest", "publish", "cold"]
                assert all(int(match[0]) == frontier for match in trace)
                assert [int(match[4]) for match in trace] == [0, 1, 0, 1]
                traces[frontier] = trace
        rows_by_build[label] = receipts
        traces_by_build[label] = traces
        transactions_by_build[label] = transactions
        if label == "direct-release":
            direct_path = working
            direct_head = head
            continue
        if direct_path is not None:
            pruning["compare_tables"](direct_path, working, paired_heads=(direct_head, head))
            direct_path.unlink()
        working.unlink()
    assert rows_by_build[first] == rows_by_build[second]
    if first == "direct-release":
        assert transactions_by_build[first] == transactions_by_build[second]
        for frontier, direct in traces_by_build[first].items():
            memo = traces_by_build[second][frontier]
            assert int(direct[0][2]) > int(memo[0][2])
            assert memo[0][3:] == direct[0][3:]
            assert memo[1:3] == direct[1:3]
    assert [row["name"] for row in rows_by_build[first]] == [
        "closureClear", "closurePruneCollect", "closurePruneObserve", "closurePruneNotify",
        "closurePruneReobserve", "closurePruneNotify",
    ]
    print(f"Matched all six receipts and verified frontiers 0 through 6 at population {size}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[7])
    parser.add_argument("--sizes", nargs="+", type=int, choices=(1024, 1_000_000),
                        default=(1024, 1_000_000))
    parser.add_argument("--release-baseline", type=Path,
                        help="Compare this direct-query release executable to a release build of --repo")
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

    def build(*options):
        return common["build"](repo, trial["SQLITE"], "ih_aot_combined_restart", features, *options)

    if args.release_baseline is None:
        binaries = {"debug": build(), "release": build("--release")}
    else:
        binaries = {
            "direct-release": args.release_baseline.resolve(),
            "memo-release": build("--release"),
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
