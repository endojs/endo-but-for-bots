import csv
import collections
import pathlib
import sys

directory = pathlib.Path(sys.argv[1])

def read(label):
    with (directory / f"{label}.tsv").open() as file:
        rows = list(csv.DictReader(file, delimiter="\t", quoting=csv.QUOTE_NONE))
    by_path = {row["path"]: row for row in rows}
    assert len(rows) == len(by_path) and rows
    return by_path

old, new = read("old"), read("new")
assert list(old) == list(new)
for path, before in old.items():
    for field in ("blob", "flags", "negative", "includes"):
        assert before[field] == new[path][field], (path, field)

with (directory / "summary.txt").open("w") as summary:
    def line(value):
        print(value)
        print(value, file=summary)

    line(f"Roster: {len(old)}")
    for group, count in sorted(collections.Counter(path.rsplit("/", 1)[0] for path in old).items()):
        line(f"{group}: {count}")
    for label, rows in (("old", old), ("new", new)):
        totals = collections.Counter(row["classification"] for row in rows.values())
        line(f"{label} subject-completion-with-receipt: {sum(row['raw'] != '-' for row in rows.values())}")
        for category, count in sorted(totals.items()):
            line(f"{label} {category}: {count}")
    changes = [path for path in old if old[path] != new[path]]
    line(f"Cases changed: {len(changes)}")
    with (directory / "changes.tsv").open("w") as output:
        print("case\tfield\told\tnew", file=output)
        for path in changes:
            for field in old[path]:
                if old[path][field] != new[path][field]:
                    print(path, field, old[path][field], new[path][field], sep="\t", file=output)
    assert not changes, "case-level difference"
