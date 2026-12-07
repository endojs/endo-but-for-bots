#!/usr/bin/env python3
"""Verify strict ledger coverage and compare the earlier locked-runner subset."""
import argparse
from collections import Counter, defaultdict
import csv
import gzip
import hashlib
import json
from pathlib import Path

from sweep import outcome, roster

PRIOR_SUBJECTS_SHA256 = "f9220daf17498e13d6f8c3b5c5f90f66ffdd7c9802d73b2aac4bd91188503ff3"
PRIOR_HARNESS_SHA256 = "ff7ce1535eb79717718d786a5d8b812138450a58ef0bc2d639c9fe7aaf9042cd"


csv.field_size_limit(64 * 1024 * 1024)


def read_table(path):
    read = gzip.open if path.suffix == ".gz" else Path.open
    with read(path, "rt", encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


def aggregate_sha(paths, hashes):
    digest = hashlib.sha256()
    for path in sorted(paths):
        digest.update(f"{path}\t{hashes[path]}\n".encode())
    return digest.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "strict", "identity", "previous", "batches", "out"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    selected = roster(args.inventory)
    strict = read_table(args.strict)
    by_path = {row["path"]: row for row in strict}
    assert len(by_path) == len(strict) == len(selected)
    assert [row["path"] for row in selected] == [row["path"] for row in strict]
    identity = read_table(args.identity)
    assert all(row["status"] == "match" for row in identity)
    assert {r["path"] for r in identity if r["kind"] == "subject"} == set(by_path)
    hashes = {r["path"]: r["archive_sha256"] for r in identity}
    previous = read_table(args.previous)
    assert len(previous) == 317
    assert aggregate_sha((r["path"] for r in previous), hashes) == PRIOR_SUBJECTS_SHA256
    assert aggregate_sha((r["path"] for r in identity if r["kind"] == "harness"
                          and r["path"].endswith(".js")), hashes) == PRIOR_HARNESS_SHA256

    transitions = Counter()
    by_area = defaultdict(Counter)
    by_kind = defaultdict(Counter)
    diagnostics = Counter()
    reason_counts = Counter()
    for row, inventory in zip(strict, selected):
        diagnostics[row["diagnostic_class"]] += 1
        by_area[row["path"].split("/")[1]][row["verdict"]] += 1
        by_kind[inventory["kind"]][row["verdict"]] += 1
        reason_counts[(row["verdict"], row["reason"])] += 1
    args.out.mkdir(parents=True, exist_ok=True)
    with (args.out / "matched-prior.tsv").open("w", encoding="utf-8", newline="") as output:
        writer = csv.writer(output, delimiter="\t", lineterminator="\n")
        writer.writerow(("path", "previous_verdict", "previous_reason", "current_verdict",
                         "current_reason", "same_verdict_and_reason"))
        for previous_row in sorted(previous, key=lambda r: r["path"]):
            path = previous_row["path"]
            old_verdict, old_reason = outcome(previous_row["native_locked"])
            new_verdict, new_reason = (by_path[path][k] for k in ("verdict", "reason"))
            transitions[f"{old_verdict}->{new_verdict}"] += 1
            writer.writerow((path, old_verdict, old_reason, new_verdict, new_reason,
                             (old_verdict, old_reason) == (new_verdict, new_reason)))
    attempts = Counter()
    with (args.out / "batch-attempts.tsv").open("w", encoding="utf-8", newline="") as output:
        writer = csv.writer(output, delimiter="\t", lineterminator="\n")
        writer.writerow(("batch", "npaths", "state", "diagnostic", "elapsed_seconds"))
        for name in sorted(args.batches.glob("*.attempt")):
            part = json.loads(name.read_text(encoding="utf-8"))
            attempts[part["state"]] += 1
            writer.writerow((name.stem, len(part["paths"]), part["state"], part["detail"],
                             f'{part["seconds"]:.3f}'))
    summary = {
        "verdicts": Counter(r["verdict"] for r in strict),
        "diagnostics": {key: value for key, value in diagnostics.items() if key != "-"},
        "area": by_area, "historical_inventory_kind": by_kind,
        "strict_case_reported_file_outcomes": Counter(r["file_outcome"] for r in strict),
        "batch_attempt_states": attempts,
        "comparable_locked_subset_transitions": transitions,
        "most_frequent_outcome_reasons": [
            {"verdict": verdict, "reason": reason, "count": count}
            for (verdict, reason), count in reason_counts.most_common(60)
        ],
    }
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n",
                                           encoding="utf-8")


if __name__ == "__main__":
    main()
