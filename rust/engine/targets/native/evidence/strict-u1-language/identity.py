#!/usr/bin/env python3
"""Compare the selected subject and harness bytes with the pinned Test262 export."""
import argparse
from collections import Counter
import gzip
import hashlib
import io
import json
from pathlib import Path
import tarfile

from sweep import file_sha, roster

TAR_SHA256 = "4aa140c0bde224ee34c2239c177acbcb0cb62bc77007c1355bc46f877fea5508"
EXPORT = "test262-380d42b73e4b386bdd4364655ca130b03c3ba735"


def identities(contents):
    header = f"blob {len(contents)}\0".encode("ascii")
    return hashlib.sha256(contents).hexdigest(), hashlib.sha1(header + contents).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "corpus", "export", "manifest"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    assert file_sha(args.export) == TAR_SHA256
    subjects = {row["path"] for row in roster(args.inventory)}
    harness_on_disk = {name.relative_to(args.corpus).as_posix()
                       for name in (args.corpus / "harness").rglob("*") if name.is_file()}
    records = []
    seen = set()
    harness_in_archive = set()
    with tarfile.open(args.export, "r|gz") as archive:
        for member in archive:
            if not member.isfile():
                continue
            path = member.name.removeprefix(EXPORT + "/")
            if path not in subjects and not path.startswith("harness/"):
                continue
            assert path not in seen, path
            seen.add(path)
            is_harness = path.startswith("harness/")
            if is_harness:
                harness_in_archive.add(path)
            content = archive.extractfile(member).read()
            sha256, blob = identities(content)
            disk = args.corpus / path
            actual_sha = file_sha(disk) if disk.is_file() else "-"
            status = "match" if actual_sha == sha256 else ("missing-disk" if actual_sha == "-" else "mismatch")
            records.append(("harness" if is_harness else "subject", path, sha256, blob, actual_sha, status))
    for path in sorted(subjects - seen):
        disk = args.corpus / path
        actual_sha = file_sha(disk) if disk.is_file() else "-"
        records.append(("subject", path, "-", "-", actual_sha, "missing-archive"))
    for path in sorted(harness_on_disk - harness_in_archive):
        records.append(("harness", path, "-", "-", file_sha(args.corpus / path), "missing-archive"))
    with args.manifest.open("wb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", mtime=0) as zipped:
        with io.TextIOWrapper(zipped, encoding="utf-8", newline="") as text:
            text.write("kind\tpath\tarchive_sha256\tarchive_git_blob\tdisk_sha256\tstatus\n")
            for row in sorted(records, key=lambda row: (row[0], row[1])):
                text.write("\t".join(row) + "\n")
    counts = Counter((row[0], row[-1]) for row in records)
    print(json.dumps({f"{kind}/{state}": count for (kind, state), count in counts.items()},
                     sort_keys=True))
    assert all(status == "match" for _, status in counts)


if __name__ == "__main__":
    main()
