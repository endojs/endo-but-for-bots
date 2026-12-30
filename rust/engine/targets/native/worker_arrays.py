"""Compare restarted and resident outbound drains with the production Ironhorse peer.

Run from the repository root after building the release worker and both bundles:
    python3 -B rust/engine/targets/native/worker_arrays.py
"""

import argparse
from contextlib import closing
from hashlib import sha256
import json
import os
from pathlib import Path
import sqlite3
from struct import Struct
import subprocess
from tempfile import TemporaryDirectory

from array_results import verify_arrays
from test_worker_resume import check_ready, clean_exit, expect, request

ROOT = Path(__file__).resolve().parents[4]
DRIVER = ROOT / "packages/thixotrope/scripts/measure-ironhorse-arrays.mjs"
BUNDLES = ("boot.js", "worker-peer.js")
METER_SECTION = 5
ARRAY_SECTION = 6

# Match ironhorse-snapshot's encode_array_rows_into and SLOT_RECORD_BYTES.
ARRAY_COUNT = Struct(">I")
ARRAY_HEADER = Struct(">III")
ARRAY_ITEM_BYTES = 4 + 20


def array_observation(arrays, retained_entries):
    if len(arrays) < ARRAY_COUNT.size:
        raise ValueError("array section is missing its row count")
    (row_count,) = ARRAY_COUNT.unpack_from(arrays)
    offset = ARRAY_COUNT.size
    retained = None
    for _ in range(row_count):
        if len(arrays) - offset < ARRAY_HEADER.size:
            raise ValueError("array section has a truncated row header")
        owner, length, item_count = ARRAY_HEADER.unpack_from(arrays, offset)
        end = offset + ARRAY_HEADER.size + item_count * ARRAY_ITEM_BYTES
        if end > len(arrays):
            raise ValueError("array section has truncated item records")
        if length == item_count == retained_entries:
            if retained is not None:
                raise ValueError("array section has multiple retained array candidates")
            retained = {
                "retainedOwner": owner,
                "retainedOffset": offset,
                "retainedSha256": sha256(memoryview(arrays)[offset:end]).hexdigest(),
            }
        offset = end
    expect(offset, len(arrays))
    if retained is None:
        raise ValueError("array section has no retained array")
    return {
        "arrayBytes": len(arrays),
        "arraySha256": sha256(arrays).hexdigest(),
        **retained,
    }


def observe_resident_checkpoints(heap):
    # This copy alone records the actual row updates. The manifest is written
    # last in the same transaction as the small sections.
    with closing(sqlite3.connect(heap)) as db, db:
        meter, arrays = [
            db.execute("SELECT bytes FROM small_sections WHERE id = ?", (section,))
            .fetchone()[0]
            for section in (METER_SECTION, ARRAY_SECTION)
        ]
        db.executescript(f"""
            CREATE TABLE array_checkpoint_updates (bytes INTEGER NOT NULL);
            CREATE TABLE array_checkpoint_sections (
                sequence INTEGER PRIMARY KEY,
                meter BLOB NOT NULL,
                arrays BLOB NOT NULL,
                updates INTEGER NOT NULL,
                update_bytes INTEGER NOT NULL
            );
            CREATE TRIGGER observe_array_update
            AFTER UPDATE OF bytes ON small_sections WHEN NEW.id = {ARRAY_SECTION}
            BEGIN
                INSERT INTO array_checkpoint_updates VALUES (length(NEW.bytes));
            END;
            CREATE TRIGGER observe_checkpoint_sections
            AFTER UPDATE ON meta WHEN NEW.key = 'manifest'
            BEGIN
                INSERT INTO array_checkpoint_sections (meter, arrays, updates, update_bytes)
                SELECT
                    (SELECT bytes FROM small_sections WHERE id = {METER_SECTION}),
                    (SELECT bytes FROM small_sections WHERE id = {ARRAY_SECTION}),
                    count(*), coalesce(sum(bytes), 0)
                FROM array_checkpoint_updates;
                DELETE FROM array_checkpoint_updates;
            END;
        """)
    return meter, arrays


def resident_checkpoints(binary, boot_paths, heap, workload, limits):
    command = [
        binary,
        heap,
        workload["workerProfile"],
        heap.with_suffix(".lock"),
        json.dumps({**limits, "heapMode": "resume"}),
        *boot_paths,
    ]
    results = []
    with subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True,
    ) as proc:
        try:
            ready = check_ready(proc, workload["seed"]["token"])
            tokens = {ready["token"]}
            next_token = ready["nextToken"]
            for cycle in workload["cycles"]:
                # Match ironhorse-engine.js: the envelope's compact JSON is
                # itself quoted as a string literal in the dispatch source.
                message = json.dumps(cycle["inbound"], separators=(",", ":"))
                source = f"thixotropeDispatch({json.dumps(message)});"
                delivery = request(
                    proc, op="deliver", source=source,
                    budget=limits["crankBudget"], drainBudget=limits["crankBudget"],
                )
                outbound = json.loads(delivery["result"])
                for frame in outbound:
                    if frame.get("t") != "f" or not isinstance(frame.get("b64"), str):
                        raise ValueError("unexpected outbound duct envelope")
                committed = request(
                    proc, op="checkpoint", token=next_token, close=False,
                )
                expect(committed["token"], next_token)
                if next_token in tokens:
                    raise ValueError("resident checkpoint reused a commit token")
                tokens.add(next_token)
                results.append({
                    "token": committed["token"],
                    "outbound": [{"b64": frame["b64"]} for frame in outbound],
                })
                next_token = committed["nextToken"]
            clean_exit(proc)
        finally:
            if proc.poll() is None:
                proc.kill()
    return results


def add_resident_control(binary, boot_paths, seed_dir, workload, limits, retained_entries):
    heap = seed_dir / f"{workload['name']}.sqlite"
    if not heap.is_file() or heap.with_name(heap.name + "-wal").exists():
        raise ValueError(f"expected a closed resident seed at {heap}")
    meter, arrays = observe_resident_checkpoints(heap)
    seed_observation = array_observation(arrays, retained_entries)
    seed = workload["seed"]
    expect(meter.hex(), seed["meterHex"])
    for field in ("arrayBytes", "arraySha256"):
        expect(seed_observation[field], seed[field])
    seed.update(seed_observation)

    results = resident_checkpoints(binary, boot_paths, heap, workload, limits)
    with closing(sqlite3.connect(heap)) as db:
        rows = db.execute("""
            SELECT meter, arrays, updates, update_bytes
            FROM array_checkpoint_sections ORDER BY sequence
        """).fetchall()
        expect(db.execute("SELECT count(*) FROM array_checkpoint_updates").fetchone(), (0,))
    expect(len(rows), len(workload["cycles"]))
    for cycle, result, (meter, arrays, updates, update_bytes) in zip(
        workload["cycles"], results, rows, strict=True,
    ):
        if updates not in (0, 1):
            raise ValueError(f"expected at most one array section update, got {updates}")
        expect(update_bytes, len(arrays) if updates else 0)
        cycle["resident"] = {
            **result,
            **array_observation(arrays, retained_entries),
            "meterHex": meter.hex(),
            "arrayUpdateBytes": update_bytes,
        }


def measure_worker_arrays(binary, boot_directory):
    boot_paths = tuple(boot_directory / name for name in BUNDLES)
    with TemporaryDirectory(prefix="ironhorse-arrays-") as scratch:
        seed_dir = Path(scratch).resolve()
        env = {
            **os.environ,
            "THIXOTROPE_IRONHORSE_WORKER": str(binary),
            "THIXOTROPE_BOOT_DIR": str(boot_directory),
        }
        report = json.loads(subprocess.check_output(
            ["node", DRIVER, seed_dir], cwd=ROOT, env=env, text=True, timeout=300,
        ))
        expect(report["workerSha256"], sha256(binary.read_bytes()).hexdigest())
        expect(report["bootSha256"], [sha256(path.read_bytes()).hexdigest() for path in boot_paths])
        for workload in report["workloads"]:
            add_resident_control(
                binary, boot_paths, seed_dir, workload, report["limits"],
                report["retainedEntries"],
            )
    report["checks"] = verify_arrays(report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--worker", type=Path, default=ROOT / "target/release/thixotrope-ironhorse-worker",
    )
    parser.add_argument(
        "--boot-dir", type=Path, default=ROOT / "packages/thixotrope/dist-ironhorse",
    )
    args = parser.parse_args()
    report = measure_worker_arrays(
        args.worker.resolve(strict=True), args.boot_dir.resolve(strict=True),
    )
    print(json.dumps(report))


if __name__ == "__main__":
    main()
