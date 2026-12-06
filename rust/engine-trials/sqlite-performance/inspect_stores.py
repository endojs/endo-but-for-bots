"""Inspect durable rows once after the timed runs."""
import argparse
from contextlib import closing
import json
import sqlite3
import subprocess
import tempfile
from pathlib import Path


def run_child(binary, command, engine, path, kind, size):
    subprocess.run(
        [binary, command, engine, path, kind, str(size), "1", "1"],
        stdout=subprocess.DEVNULL, check=True, timeout=120,
    )


def collection_row(path):
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        return db.execute("SELECT length(bytes), hex(hash) FROM small_sections WHERE id=7").fetchone()


def pigiron_cycles(path):
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        return db.execute(
            """SELECT COUNT(*) FROM pigiron_record
               WHERE space=1 AND substr(key, 1, 1)=x'02'
                 AND substr(key, 10)=x'006e006500780074'"""
        ).fetchone()[0]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.absolute()
    with tempfile.TemporaryDirectory(prefix="paired-sqlite-inspect-") as tmp:
        for size in (1024, 32768, 131072):
            for kind in ("read", "replace"):
                path = Path(tmp) / "ironhorse.sqlite"
                run_child(binary, "seed", "ih", path, kind, size)
                before = collection_row(path)
                run_child(binary, "session", "ih", path, kind, size)
                after = collection_row(path)
                run_child(binary, "verify", "ih", path, kind, size)
                assert (before == after) == (kind == "read")
                print(json.dumps({"engine": "ih", "kind": kind, "size": size,
                                  "collection_before": before, "collection_after": after}))
                path.unlink()
        for size in (128, 2048):
            path = Path(tmp) / "pigiron.sqlite"
            run_child(binary, "seed", "pi", path, "gc", size)
            before = pigiron_cycles(path)
            run_child(binary, "session", "pi", path, "gc", size)
            after = pigiron_cycles(path)
            run_child(binary, "verify", "pi", path, "gc", size)
            assert before == after == size
            print(json.dumps({"engine": "pi", "kind": "gc", "size": size,
                              "cycle_properties_before": before, "cycle_properties_after": after}))
            path.unlink()


if __name__ == "__main__":
    main()
