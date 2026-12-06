#!/usr/bin/env python3
"""Exercise M4A1 commit rollback and reader pairing on closed native stores."""

from contextlib import closing
import os
from pathlib import Path
import runpy
import shutil
import sqlite3
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
fixture = runpy.run_path(str(HERE / "run.py"))
closure = fixture["closure"]
trial = fixture["trial"]
read_tables = closure["read_tables"]


def main():
    build = trial["COMMON"]["build"]
    producer = build(trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = build(trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"])
    with tempfile.TemporaryDirectory(prefix="ih-array-publication-") as name:
        directory = Path(name)
        atoms = directory / "atoms"
        atoms.mkdir()
        combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        binding = closure["prepare"](
            atoms, producer, fixture=HERE, drivers=fixture["DRIVERS"], binding_file="indexed-array-bindings.bin",
        )

        def run(db, layout, begin, end):
            return trial["consume"](
                consumer, db, atoms, "fulfill", begin, end, combined, mode=(layout + "-arrays", binding),
            )

        def refuse(db, layout, begin, end, reason):
            before = read_tables(db)
            result = subprocess.run(
                [consumer, db, atoms, "fulfill", str(begin), str(end), combined, layout + "-arrays", binding],
                env={**os.environ, "RUST_MIN_STACK": "33554432"}, text=True, capture_output=True,
            )
            assert result.returncode != 0 and reason in result.stderr, result
            assert read_tables(db) == before

        current = directory / "array.sqlite"
        legacy = directory / "legacy.sqlite"
        _, output = run(current, "projection", 0, 2)
        identity, _ = fixture["trace"](output, 0, 2)
        run(legacy, "indexed", 0, 2)
        refuse(current, "indexed", 2, 2, "incompatible indexed publication open mode")
        refuse(legacy, "projection", 2, 2, "incompatible indexed publication open mode")

        stale = directory / "stale.sqlite"
        shutil.copyfile(current, stale)
        with closing(sqlite3.connect(stale)) as conn:
            changed = conn.execute(
                "UPDATE meta SET value = zeroblob(24) WHERE key = ?",
                ("native-publication:indexed-arrays:generation",),
            )
            assert changed.rowcount == 1
            conn.commit()
        refuse(stale, "projection", 2, 2, "indexed Array generation mismatch")

        # Reject only after the Array edit has installed index 7 inside the real transaction.
        owner = identity["owner"]
        with closing(sqlite3.connect(current)) as conn:
            assert conn.execute(
                "SELECT count(*) FROM indexed_array_item WHERE owner = ? AND idx = 7", (owner,),
            ).fetchone() == (0,)
            conn.execute(
                "CREATE TRIGGER reject_array_edit BEFORE UPDATE ON meta "
                "WHEN NEW.key = 'manifest' AND EXISTS "
                f"(SELECT 1 FROM indexed_array_item WHERE owner = {owner:d} AND idx = 7) "
                "BEGIN SELECT RAISE(ABORT, 'array edit observed before rollback'); END"
            )
            conn.commit()
        refuse(current, "projection", 2, 3, "array edit observed before rollback")
        with closing(sqlite3.connect(current)) as conn:
            conn.execute("DROP TRIGGER reject_array_edit")
            conn.commit()
        retried, _ = run(current, "projection", 2, 4)
        comparison, _ = run(legacy, "indexed", 2, 4)
        assert closure["logical"](retried) == closure["logical"](comparison)
        print("Reader pairing, stale generation, precommit rollback and exact retry passed.")


if __name__ == "__main__":
    main()
