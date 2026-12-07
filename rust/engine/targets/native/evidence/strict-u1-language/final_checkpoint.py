#!/usr/bin/env python3
"""Recover a final in-flight batch from bounded reports without rerunning completed cases."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import json
from pathlib import Path

from sweep import file_sha, observe, outcome, roster

FILE_ONLY = (
    "oracle-nontermination:", "ironhorse-hang:", "ironhorse-worker-panic:"
)


def salvage_reports(out, target):
    found = {}
    for meta in sorted(out.glob("*.attempt")):
        prefix = meta.stem
        attempt = json.loads(meta.read_text())
        if attempt["state"] != "reported" or not target.intersection(attempt["paths"]):
            continue
        json_path = out / f"{prefix}.json"
        list_path = out / f"{prefix}.expect"
        if not (json_path.is_file() and list_path.is_file()):
            continue
        report = json.loads(json_path.read_text())
        assert report["run_id"] == prefix and report["schema"] == "ironhorse-test262-batch/1"
        by_path = {"test/" + item["path"]: item for item in report["cases"]}
        for line in list_path.read_text().splitlines():
            if not line or line.startswith("#"):
                continue
            name, mode, raw = line.split(maxsplit=2)
            path = "test/" + name
            if path not in target:
                continue
            if mode == "strict":
                verdict, reason = outcome(raw)
                found[path] = [path, verdict, reason, prefix, by_path[path]]
        for path in target.intersection(by_path):
            if path not in found and by_path[path]["reason"].startswith(FILE_ONLY):
                found[path] = [path, "missing-observation", attempt["detail"], prefix, by_path[path]]
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "corpus", "runner", "batches", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    out, corpus, runner = (path.resolve() for path in (args.batches, args.corpus, args.runner))
    config = json.loads((out / "run.json").read_text())
    assert config["roster"] == file_sha(args.inventory)
    assert config["binary"] == file_sha(runner)
    assert config["corpus"] == str(corpus)
    paths = [r["path"] for r in roster(args.inventory)]
    found = {row[0]: row for checkpoint in sorted(out.glob("*.done"))
             for row in json.loads(checkpoint.read_text())}
    target = set(paths).difference(found)
    assert len(target) <= config["batch_size"]
    found.update(salvage_reports(out, target))
    pending = sorted(target.difference(found))
    parts = [pending[:len(pending) // 2], pending[len(pending) // 2:]]
    print(f"{len(found)}/{len(paths)} retained; running {len(pending)} unresolved paths", flush=True)
    with ThreadPoolExecutor(max_workers=2) as pool:
        jobs = [pool.submit(observe, part, out, corpus, runner, f"last-{i}",
                            config["case_timeout"], config["batch_timeout"])
                for i, part in enumerate(parts) if part]
        for job in jobs:
            found.update(job.result())
    assert set(found) == set(paths)
    with args.output.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(("path", "verdict", "reason", "batch", "file_outcome", "file_reason",
                         "strict_skipped", "computron_gap"))
        for path in paths:
            _, verdict, reason, tag, item = found[path]
            writer.writerow((path, verdict, reason, tag, *(item.get(key, "-")
                            for key in ("outcome", "reason", "strict_skipped", "computron_gap"))))


if __name__ == "__main__":
    main()
