#!/usr/bin/env python3
"""Execute the historical strict roster with unmodified locked native endot-ih."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
import csv
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import time


def roster(path):
    with gzip.open(path, "rt", encoding="utf-8", newline="") as stream:
        rows = [r for r in csv.DictReader(stream, delimiter="\t") if r["variant"] == "strict"]
    assert len(rows) == len({r["path"] for r in rows}) == 38_181
    return sorted(rows, key=lambda r: r["path"])


def file_sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def atomic_json(path, data):
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(data, ensure_ascii=True) + "\n", encoding="utf-8")
    temp.replace(path)


def outcome(raw):
    first, _, detail = raw.partition(":")
    if first == "fail" and detail.startswith('"'):
        detail = json.loads(detail)
    if first not in {"pass", "fail", "skip"}:
        raise ValueError(raw)
    return first, detail


def observe(batch, cwd, corpus, runner, prefix, case_timeout, batch_timeout):
    expectations = cwd / f"{prefix}.expect"
    report = cwd / f"{prefix}.json"
    log = cwd / f"{prefix}.log"
    command = [
        str(runner), "--test262-dir", str(corpus), "--oracle", "-l",
        "--case-timeout", str(case_timeout), "--run-id", prefix,
        "--json", str(report), "--update-expectations", str(expectations),
        *(str(corpus / path) for path in batch),
    ]
    expectations.unlink(missing_ok=True)
    report.unlink(missing_ok=True)
    start = time.monotonic()
    with log.open("wb") as stream:
        try:
            process = subprocess.run(command, stdout=stream, stderr=subprocess.STDOUT,
                                     timeout=batch_timeout, check=False)
            state = "reported" if process.returncode in (0, 1) else "runner-failure"
            detail = f"exit={process.returncode}"
        except subprocess.TimeoutExpired:
            state = "batch-timeout"
            detail = f"timeout={batch_timeout}s"
    summary = {"state": state, "detail": detail, "seconds": time.monotonic() - start, "paths": batch}
    atomic_json(cwd / f"{prefix}.attempt", summary)
    if state == "reported" and not (expectations.is_file() and report.is_file()):
        state = "runner-failure"
        detail += "; runner did not write both reports"
    found = {}
    if report.is_file() and expectations.is_file():
        try:
            document = json.loads(report.read_text(encoding="utf-8"))
            assert document["schema"] == "ironhorse-test262-batch/1"
            assert document["run_id"] == prefix
            per_file = {"test/" + case["path"]: case for case in document["cases"]}
            assert len(per_file) == len(document["cases"])
            assert set(per_file) <= set(batch)
            for line in expectations.read_text(encoding="utf-8").splitlines():
                if not line or line.startswith("#"):
                    continue
                name, mode, raw = line.split(maxsplit=2)
                path = "test/" + name
                assert path in batch
                if mode != "strict":
                    continue
                assert path not in found and path in per_file
                verdict, reason = outcome(raw)
                found[path] = [path, verdict, reason, prefix, per_file[path]]
        except (AssertionError, KeyError, ValueError) as error:
            found.clear()
            state = "runner-failure"
            detail += f"; invalid runner reports: {error}"
    unresolved = [path for path in batch if path not in found]
    if len(unresolved) > 1:
        half = len(unresolved) // 2
        for tag, part in (("a", unresolved[:half]), ("b", unresolved[half:])):
            found.update(observe(part, cwd, corpus, runner, f"{prefix}-{tag}",
                                 case_timeout, batch_timeout))
    elif unresolved:
        path = unresolved[0]
        if len(batch) > 1:
            found.update(observe(unresolved, cwd, corpus, runner, f"{prefix}-single",
                                 case_timeout, batch_timeout))
        else:
            if state == "reported":
                state = "missing-observation"
            found[path] = [path, state, detail, prefix, {}]
    return found


def batch_run(index, paths, out, corpus, runner, config):
    checkpoint = out / f"{index:04}.done"
    if checkpoint.exists():
        records = json.loads(checkpoint.read_text(encoding="utf-8"))
        assert [row[0] for row in records] == paths
        return records, True
    ready = [path for path in paths if (corpus / path).is_file()]
    found = {path: [path, "missing-source", "file missing", "-", {}]
             for path in paths if path not in ready}
    if ready:
        found.update(observe(ready, out, corpus, runner, f"{index:04}", **config))
    records = [found[path] for path in paths]
    atomic_json(checkpoint, records)
    return records, False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "corpus", "runner", "out"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--workers", type=int, default=3)
    parser.add_argument("--batch-size", type=int, default=48)
    parser.add_argument("--case-timeout", type=int, default=10)
    parser.add_argument("--batch-timeout", type=int, default=100)
    args = parser.parse_args()
    paths = [row["path"] for row in roster(args.inventory)]
    out, corpus, runner = (p.resolve() for p in (args.out, args.corpus, args.runner))
    out.mkdir(parents=True, exist_ok=True)
    config = {"case_timeout": args.case_timeout, "batch_timeout": args.batch_timeout}
    identity = {"roster": file_sha(args.inventory), "binary": file_sha(runner),
                "corpus": str(corpus), "batch_size": args.batch_size, **config}
    pin = out / "run.json"
    if pin.exists():
        assert json.loads(pin.read_text()) == identity
    else:
        atomic_json(pin, identity)
    batches = [paths[start:start + args.batch_size]
               for start in range(0, len(paths), args.batch_size)]
    start = time.monotonic()
    progress = 0
    new = 0
    counts = Counter()
    rows = {}
    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        tasks = [pool.submit(batch_run, i, batch, out, corpus, runner, config)
                 for i, batch in enumerate(batches)]
        for i, future in enumerate(as_completed(tasks), start=1):
            records, cached = future.result()
            rows.update((row[0], row[1:]) for row in records)
            counts.update(row[1] for row in records)
            progress += len(records)
            if not cached:
                new += len(records)
            if i <= 6 or i % 10 == 0 or i == len(tasks):
                elapsed = time.monotonic() - start
                speed = new / elapsed
                eta = (len(paths) - progress) / speed if speed else 0
                print(f"{progress}/{len(paths)} paths ({i}/{len(tasks)} batches), "
                      f"{speed:.1f} new paths/s, ETA {eta:.0f}s, {dict(counts)}",
                      flush=True)
    assert len(rows) == len(paths)
    with (out / "strict.tsv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(("path", "verdict", "reason", "batch", "file_outcome", "file_reason",
                         "strict_skipped", "computron_gap"))
        for path in paths:
            status, reason, part, record = rows[path]
            writer.writerow((path, status, reason, part, *(
                record.get(key, "-")
                for key in ("outcome", "reason", "strict_skipped", "computron_gap")
            )))
    print(json.dumps(counts, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()
