#!/usr/bin/env python3
"""Retain file-level reports when the runner omits a strict mode record."""
import argparse
import csv
import gzip
import io
import json
from pathlib import Path


csv.field_size_limit(64 * 1024 * 1024)


def diagnose(row):
    reason = row["reason"] + " " + row["file_reason"]
    if "ironhorse-hang:" in reason:
        return "ironhorse-case-timeout"
    if "oracle-nontermination:" in reason:
        return "oracle-case-timeout"
    if "ironhorse-worker-panic:" in reason:
        return "ironhorse-worker-panic"
    if "missing-harness:" in reason:
        return "missing-harness"
    if row["verdict"] not in {"pass", "fail", "skip"}:
        return row["verdict"]
    return "-"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("batches", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--strict-file", type=Path)
    args = parser.parse_args()
    selected = args.strict_file or args.batches / "strict.tsv"
    with selected.open(encoding="utf-8", newline="") as source:
        table = csv.DictReader(source, delimiter="\t")
        fields = (*table.fieldnames, "diagnostic_class")
        with args.output.open("wb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", mtime=0) as zip:
            with io.TextIOWrapper(zip, encoding="utf-8", newline="") as text:
                writer = csv.DictWriter(text, fields, delimiter="\t", lineterminator="\n")
                writer.writeheader()
                count = 0
                for row in table:
                    if row["verdict"] == "missing-observation":
                        report = args.batches / f'{row["batch"]}.json'
                        if report.exists():
                            batch = json.loads(report.read_text())
                            assert batch["run_id"] == row["batch"]
                            matched = [item for item in batch["cases"]
                                       if "test/" + item["path"] == row["path"]]
                            if matched:
                                [item] = matched
                                for field in ("outcome", "reason", "strict_skipped", "computron_gap"):
                                    table_key = "file_" + field if field in {"outcome", "reason"} else field
                                    row[table_key] = item[field]
                    row["diagnostic_class"] = diagnose(row)
                    writer.writerow(row)
                    count += 1
    assert count == 38_181


if __name__ == "__main__":
    main()
