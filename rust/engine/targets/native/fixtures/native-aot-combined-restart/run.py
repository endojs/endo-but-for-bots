#!/usr/bin/env python3
"""Compare both frozen await histories across native publication backends."""
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import sqlite3
import struct
import subprocess
import sys
import tempfile

from grouped import check_grouped, inspect_refusal

FIXTURE = Path(__file__).resolve().parent
TRIAL = FIXTURE.parent / "native-aot-trial"
COMMON = runpy.run_path(str(FIXTURE.parent / "native-aot-closure-restart" / "run.py"))
ENGINE = COMMON["ENGINE"]
REPO = COMMON["REPO"]
SQLITE = COMMON["SQLITE"]
NATIVE_FEATURE = COMMON["NATIVE_FEATURE"]
MAPPED = ("child", "homeProbe")
DRIVERS = ("seed", "prefix", "fulfill", "reject", "finish", "observe", "mappedReopen")
DELIVERY = re.compile(
    r"combined (\w+) raw=(\d+) whole=(\d+) remaining=(\d+) dispatches=(\d+)"
    r" effects=(\[.*\]) frontier=(\d+) allocator=([0-9/]+) sections=([\da-f]{64})"
)


def frozen_json(name):
    digests = {file: digest for digest, file in (
        line.split() for line in (TRIAL / "packet.sha256").read_text().splitlines()
    )}
    source = (TRIAL / name).read_bytes()
    assert hashlib.sha256(source).hexdigest() == digests[name], name
    return json.loads(source)


def prepare(directory, producer, inputs):
    bindings = bytearray()
    for group, names, context in (("mapped", MAPPED, 1), ("trusted", DRIVERS, 2)):
        assert set(inputs[group]) == set(names)
        for name in names:
            source = inputs[group][name].encode("utf-16le")
            raw = directory / f"{name}.utf16le"
            raw.write_bytes(source)
            atom = directory / f"{name}.aot"
            outcome = subprocess.check_output([
                producer, "--combined-mapped" if context == 1 else "--combined-driver", raw, atom,
            ])
            raw.unlink()
            wire = atom.read_bytes()
            spec = struct.unpack_from("<8s4H4I", wire)
            assert spec[:6] == (b"IHAOT001", 1, 5, 1, 0, 0)
            assert len(wire) == 64 + sum(spec[6:])
            identity = hashlib.sha256(wire)
            row = json.loads(outcome)
            assert row == {
                "source_utf16le_hex": source.hex(), "artifact_sha256": identity.hexdigest(),
                "entry": 0, "context": context, "verifier_profile": "IH-AOT-COMBINED-1",
            }, name
            bindings.extend(identity.digest())
            bindings.extend(struct.pack(">I", len(source) // 2))
            bindings.extend(source)
    trusted, filename = (FIXTURE / "bindings.sha256").read_text().split()
    assert filename == "bindings.bin"
    assert hashlib.sha256(bindings).hexdigest() == trusted
    (directory / filename).write_bytes(bindings)
    return trusted


def state(database):
    # Publication proofs and store incarnation identifiers depend on the
    # independent stores. Guest state and allocator tables must agree.
    tables = (
        "slot_pages", "chunk_exts", "small_sections", "page_edges",
        "free_segs", "edge_pairs", "side_tables",
    )
    with closing(sqlite3.connect(database)) as conn:
        return tuple(
            conn.execute(f"SELECT * FROM {table} ORDER BY 1, 2").fetchall() for table in tables
        )


def consume(
    consumer, db, atoms, branch, begin, end, binding, exact=None, *, mode=(), inspect=None,
):
    args = [consumer, db, atoms, branch, str(begin), str(end), binding, *mode]
    if exact is not None:
        args.append(str(exact))
    env = {**os.environ, "RUST_MIN_STACK": "33554432"}
    if inspect is None:
        result = subprocess.run(args, text=True, capture_output=True, env=env)
    else:
        result = inspect_refusal(args, env, inspect)
    print(f"{branch} {db} {begin}..{end}", flush=True)
    print(result.stdout + result.stderr, end="", flush=True)
    result.check_returncode()
    deliveries = []
    for line in result.stdout.splitlines():
        match = DELIVERY.fullmatch(line)
        if match is None:
            continue
        name, raw, whole, remaining, dispatches, effects, frontier, allocation, sections = match.groups()
        deliveries.append({
            "name": name, "raw": int(raw), "whole": int(whole), "remaining": int(remaining),
            "dispatches": int(dispatches), "effects": json.loads(effects),
            "frontier": int(frontier), "allocation": allocation, "sections": sections,
        })
    assert [row["frontier"] for row in deliveries] == list(range(begin + 1, end + 1))
    if begin:
        assert f"validated combined frontier={begin}" in result.stdout
    if exact is not None:
        refusal = re.search(
            r"combined short refusal Err\(Fuel \{ attempted_raw: Some\((\d+)\),"
            r" attempted_whole: Some\((\d+)\), last_settled_raw: (\d+) \}\)",
            result.stdout,
        )
        assert refusal is not None
        attempted_raw, attempted_whole, last_settled_raw = map(int, refusal.groups())
        assert attempted_raw == deliveries[0]["raw"]
        assert attempted_whole == exact and last_settled_raw < attempted_raw
        assert deliveries[0]["remaining"] == 0
    return deliveries, result.stdout


def check_branch(consumer, directory, atoms, branch, binding, expected):
    def run(db, begin, end, *, exact=None):
        return consume(consumer, db, atoms, branch, begin, end, binding, exact)[0]

    uninterrupted = directory / f"{branch}-uninterrupted.sqlite"
    restarted = directory / f"{branch}-restarted.sqlite"
    retried = directory / f"{branch}-retry.sqlite"
    reference = run(uninterrupted, 0, 6)
    effects = ("seed", "prefix", branch, f"finish{branch.capitalize()}", "observe", "mappedReopen")
    assert [row["name"] for row in reference] == ["seed", "prefix", branch, "finish", "observe", "mappedReopen"]
    assert [row["effects"] for row in reference] == [expected[key] for key in effects]

    assert run(":memory:", 0, 6) == reference
    for begin in range(6):
        assert run(restarted, begin, begin + 1) == reference[begin:begin + 1]
    assert run(restarted, 6, 6) == []
    assert state(restarted) == state(uninterrupted)

    assert run(retried, 0, 2) == reference[:2]
    exact = reference[2]["whole"]
    retry_reference = [{**reference[2], "remaining": 0}, *reference[3:]]
    assert run(retried, 2, 6, exact=exact) == retry_reference
    assert state(retried) == state(uninterrupted)
    return reference


def main():
    COMMON["check_consumer_dependencies"]()
    inputs = frozen_json("combined-inputs.json")
    expected = frozen_json("combined-expected.json")
    worksheet = FIXTURE.parent / "native-aot-interior-meter"
    for entry in (worksheet / "SHA256SUMS").read_text().splitlines():
        checksum, name = entry.split()
        assert hashlib.sha256((worksheet / name).read_bytes()).hexdigest() == checksum, name
    predictions = json.loads((worksheet / "corrected.json").read_text())
    recomputed = subprocess.check_output([sys.executable, "-B", worksheet / "corrected.py"])
    assert json.loads(recomputed) == predictions
    interior = [predictions["first_run_reconstruction"], predictions["holdout_prediction"]]
    subprocess.run(
        ["cargo", "test", "--offline", "--locked", "-p", SQLITE, "--test",
         "native_aot_combined_ordinary", "--", "--nocapture"],
        cwd=REPO, check=True,
    )
    producer = COMMON["build"](ENGINE, "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = COMMON["build"](REPO, SQLITE, "ih_aot_combined_restart", NATIVE_FEATURE)
    with tempfile.TemporaryDirectory(prefix="ih-combined-restart-") as temporary:
        directory = Path(temporary)
        atoms = directory / "atoms"
        atoms.mkdir()
        binding = prepare(atoms, producer, inputs)
        for branch in ("reject", "fulfill"):
            ordinary = check_branch(consumer, directory, atoms, branch, binding, expected)
            check_grouped(
                consume, consumer, directory, atoms, branch, binding, expected, ordinary,
                interior if branch == "fulfill" else [],
            )


if __name__ == "__main__":
    main()
