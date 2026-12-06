#!/usr/bin/env python3
"""Run the numeric point probes against closed SQLite seeds in fresh processes."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import uuid

import pilot


SLOTS_PER_PAGE = 256
COLLECTIONS_SECTION = 7
SLOT_PAIR = struct.Struct("<II")
SEED_ROW = struct.Struct("<QI")
RECOVERY_SUFFIXES = ("", "-wal", "-shm", "-journal")
CHILD_ENV = {"LC_ALL": "C"}


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def digest(path):
    checksum = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            checksum.update(block)
    return checksum.hexdigest()


def seed_files(database):
    for suffix in RECOVERY_SUFFIXES:
        source = Path(str(database) + suffix)
        if source.is_file():
            yield suffix, source
        elif not suffix:
            raise FileNotFoundError(database)


def clone_seed(database, destination):
    for suffix, source in seed_files(database):
        shutil.copyfile(source, Path(str(destination) + suffix))


def paths(seeds, size):
    return seeds / f"seed-{size}.sqlite", seeds / f"seed-{size}.slots"


def create_seed(executable, seeds, size, secret):
    candidate, sidecar = paths(seeds, size)
    legacy = seeds / f"legacy-{size}.sqlite"
    for database in (legacy, candidate):
        for suffix in RECOVERY_SUFFIXES:
            if Path(str(database) + suffix).exists():
                raise FileExistsError(database)
    if sidecar.exists():
        raise FileExistsError(sidecar)
    with tempfile.TemporaryFile() as rows:
        for ordinal in range(size):
            rows.write(SEED_ROW.pack(pilot.number_key(ordinal), pilot.marker(secret, ordinal)))
        rows.seek(0)
        subprocess.run(
            [str(executable), "seed", str(legacy), str(size), str(sidecar)],
            stdin=rows, env=CHILD_ENV, check=True,
        )
    clone_seed(legacy, candidate)
    subprocess.run(
        [str(executable), "convert", str(candidate)],
        stdin=subprocess.DEVNULL, env=CHILD_ENV, check=True,
    )


def payload_slots(sidecar, size):
    owners = set()
    raw = sidecar.read_bytes()
    if len(raw) != size * SLOT_PAIR.size:
        raise ValueError(f"incorrect slot sidecar length for {size}: {sidecar}")
    for pair in SLOT_PAIR.iter_unpack(raw):
        for slot in pair:
            if slot == 0 or slot in owners:
                raise ValueError(f"invalid or duplicate payload slot {slot} in {sidecar}")
            owners.add(slot)
    pages = {slot // SLOTS_PER_PAGE for slot in owners}
    return owners, pages


def child_probe(executable, mode, database, key, stdout, stderr, timeout):
    with open(os.devnull, "rb") as null, stdout.open("wb") as out, stderr.open("wb") as err:
        actions = [(os.POSIX_SPAWN_DUP2, f.fileno(), fd)
                   for fd, f in enumerate((null, out, err))]
        started = time.monotonic_ns()
        pid = os.posix_spawn(
            str(executable), [str(executable), mode, str(database), str(key)],
            CHILD_ENV, file_actions=actions, setpgroup=0,
        )

        def stop_child(*_):
            try:
                os.killpg(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

        previous = signal.signal(signal.SIGALRM, stop_child)
        signal.alarm(timeout)
        try:
            _, status, usage = os.wait4(pid, 0)
        except BaseException:
            stop_child()
            os.wait4(pid, 0)
            raise
        finally:
            signal.alarm(0)
            signal.signal(signal.SIGALRM, previous)
        elapsed = time.monotonic_ns() - started
    peak = usage.ru_maxrss
    if sys.platform == "linux":
        peak *= 1024
    if os.WIFEXITED(status):
        exit_code = os.WEXITSTATUS(status)
    else:
        exit_code = -os.WTERMSIG(status)
    return {
        "pid": pid, "exitCode": exit_code, "peakRSS": peak, "elapsedNs": elapsed,
        "startMonotonicNs": started,
    }


def translate(events, outcome, run, owners, pages, selected):
    def event(layer, phase, operation, purpose, row_class, identity, **counts):
        return {
            "type": "event", "run": run, "layer": layer, "phase": phase,
            "operation": operation, "purpose": purpose,
            "rowClass": row_class, "identity": identity, **counts,
        }

    map_owners = {row["owner"] for row in events if row["type"] == "header"}
    selected_instance_seen = False
    for row in events:
        kind = row["type"]
        phase = row["phase"]
        if kind == "slot":
            slot = row["index"]
            counts = {"acquisitions": 1, "examined": row["bytes"]}
            if selected and slot in selected:
                yield event("heap-store", phase, "fetch-slot", "selected-value", "selected",
                            f"value-{selected[0]}", **counts)
                if slot == selected[0]:
                    selected_instance_seen = True
                if selected_instance_seen and slot == selected[1] and phase == "delivery":
                    yield event("codec", phase, "decode", "selected-value", "selected",
                                f"value-{selected[0]}", selectedAccesses=1,
                                bodyAcquisitions=1, bodyDecodes=1, examined=row["bytes"])
            elif slot in owners:
                yield event("heap-store", phase, "fetch-slot", "payload", "collection",
                            f"slot-{slot}", unrelatedAccesses=1, **counts)
            else:
                row_class = "collection" if slot in map_owners else "root"
                yield event("heap-store", phase, "fetch-slot", "metadata", row_class,
                            f"slot-{slot}", **counts)
        elif kind == "page":
            page = row["page"]
            row_class = "collection" if page in pages else "root"
            yield event("heap-store", phase, "fetch-slot-page", "opaque-carriage", row_class,
                        f"slot-page-{page}", transported=row["bytes"], acquisitions=1)
            if page in pages:
                # A whole page decode inspects each contained payload record.
                for slot in range(page * SLOTS_PER_PAGE, (page + 1) * SLOTS_PER_PAGE):
                    if slot in owners and (not selected or slot not in selected):
                        yield event("codec", phase, "decode", "payload", "collection",
                                    f"slot-{slot}", unrelatedAccesses=1)
        elif kind == "projections":
            yield event("heap-store", phase, "page-edges", "metadata", "collection",
                        f"edges-{row['page']}", examined=row["bytes"], metadataRows=row["rows"])
        elif kind == "kind":
            yield event("heap-store", phase, "read-slot-kind", "reference-validation",
                        "collection", f"slot-{row['index']}", examined=1, metadataRows=1)
        elif kind == "length":
            page = row["page"]
            yield event("heap-store", phase, "read-slot-page-length", "metadata",
                        "collection" if page in pages else "root",
                        f"slot-page-{page}", metadataRows=1)
        elif kind == "chunk":
            if row["bytes"]:
                yield event("heap-store", phase, "read-chunk", "opaque-carriage", "root",
                            f"extent-{row['extent']}", transported=row["bytes"], acquisitions=1)
        elif kind == "free-segment":
            yield event("heap-store", phase, "read-free-segment", "metadata", "root",
                        f"free-segment-{row['segment']}", examined=row["bytes"], metadataRows=1)
        elif kind == "free-membership":
            yield event("heap-store", phase, "check-free-slot", "metadata", "root",
                        f"slot-{row['slot']}", examined=1, metadataRows=1)
        elif kind == "free-segment-memberships":
            yield event("heap-store", phase, "check-free-segment", "metadata", "root",
                        f"free-segment-{row['segment']}", examined=4 * row["rows"],
                        metadataRows=row["rows"])
        elif kind == "header":
            yield event("heap-store", phase, "read-map-header", "metadata", "collection",
                        f"map-{row['owner']}", examined=row["bytes"], metadataRows=1)
        elif kind == "section":
            row_class = "collection" if row["id"] == COLLECTIONS_SECTION else "root"
            yield event("heap-store", phase, "read-small-section", "restore", row_class,
                        f"section-{row['id']}", examined=row["bytes"], metadataRows=1)
        elif kind == "entry":
            yield event("heap-store", phase, "read-map-entry", "point", "collection",
                        f"map-{row['owner']}-entry-{row['ordinal']}", examined=row["bytes"],
                        entryRefs=1)
        else:
            raise ValueError(f"unknown probe event {kind!r}")

    if outcome and outcome.get("logicalSearches"):
        yield event("engine", "delivery", "map-get", "point", "collection",
                    "authorized-lookup", logicalSearches=outcome["logicalSearches"])
    if outcome and outcome["fullScanSteps"]:
        yield event("sqlite-statement", "delivery", "scan", "point", "collection",
                    "point-statement-status", scanSteps=outcome["fullScanSteps"])
    if outcome and outcome["updates"]:
        yield event("heap-store", "delivery", "stage-map", "point", "collection",
                    "map-update-attempts", staging=outcome["updates"])


def traces_for_probe(run_info, records, measurement, owners, pages, selected):
    run = run_info["run"]
    yield run_info
    outcome = None
    events = []
    try:
        for row in records:
            if outcome is not None:
                raise ValueError("unexpected record after outcome")
            if row["type"] == "outcome":
                outcome = row
            else:
                events.append(row)
        yield from translate(events, outcome, run, owners, pages, selected)
        if measurement["exitCode"]:
            raise ValueError(f"probe exited with status {measurement['exitCode']}")
        if outcome is None:
            raise ValueError("probe did not emit an outcome")
        if outcome["result"] == "undefined":
            result = {"status": "miss"}
        else:
            marker = int(outcome["result"])
            if not 0 < marker < 2**32:
                raise ValueError("probe returned a marker outside the positive uint32 range")
            result = {"status": "hit", "marker": marker}
    except (OSError, ValueError, KeyError, TypeError) as failure:
        result = {"status": "error", "error": str(failure)}
    yield {"type": "result", "run": run, **result}

    phase_ns = dict.fromkeys(pilot.PHASES, 0)
    if outcome:
        for phase in ("open", "delivery", "close"):
            phase_ns[phase] = outcome.get(phase + "Ns", 0)
    yield {
        "type": "summary", "run": run, "phaseNs": phase_ns,
        "elapsedNs": measurement["elapsedNs"], "peakRSS": measurement["peakRSS"],
        "unpartitionedNs": measurement["elapsedNs"] - sum(phase_ns.values()),
    }


def measure_probe(args, database, size, case, key, tuple_info, counters, slots):
    mode = "plain" if case == "plain" else "probe"
    stem = f"{size}-{case}"
    stdout = args.out / f"{stem}.raw.jsonl"
    stderr = args.out / f"{stem}.stderr"
    # Clone into a private, disposable location. The sidecar and secret are
    # never passed to the probe and are never copied to this directory.
    with tempfile.TemporaryDirectory(prefix="m4-clone-") as directory:
        clone = Path(directory) / "seed.sqlite"
        clone_seed(database, clone)
        measurement = child_probe(args.exe, mode, clone, key, stdout, stderr, args.timeout)
    write_json(args.out / f"{stem}.process.json", measurement)
    if mode == "plain":
        if measurement["exitCode"]:
            return False
        records = list(pilot.read_records(stdout))
        outcome = records[-1]
        return (outcome.get("type") == "outcome" and outcome["result"] == "42"
                and not any(outcome[k] for k in ("logicalSearches", "keyReads", "rows",
                                                 "slotPages", "fullScanSteps", "updates")))

    with database.open("rb") as handle:
        header = handle.read(18)
    if header[:16] != b"SQLite format 3\0":
        raise ValueError(f"invalid SQLite header in {database}")
    run_info = {
        "type": "run", "run": uuid.uuid4().hex, "arm": "candidate", "size": size,
        "case": case, "selectedNumber": key, "pid": measurement["pid"],
        "pageBytes": int.from_bytes(header[16:18], "big"),
        "tuple": tuple_info, "counters": counters,
    }
    path = args.out / f"trace-{stem}.jsonl"
    result_ok = False
    with path.open("w", encoding="utf-8") as handle:
        for row in traces_for_probe(run_info, pilot.read_records(stdout), measurement, *slots):
            handle.write(json.dumps(row, separators=(",", ":")) + "\n")
            if row["type"] == "result":
                result_ok = row["status"] != "error"
    print(path, flush=True)
    return result_ok


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seeds", type=Path, required=True)
    parser.add_argument("--secret", type=Path, required=True)
    parser.add_argument("--create", action="store_true", help="seed and convert before probing")
    parser.add_argument("--timeout", type=int, default=120, help="seconds per probe process")
    parser.add_argument("--tuple", type=Path, help="JSON object supplementing executable identity")
    args = parser.parse_args()
    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    if sys.platform not in ("darwin", "linux"):
        parser.error("ru_maxrss units are specified here only for macOS and Linux")
    args.exe = args.exe.resolve(strict=True)
    args.seeds = args.seeds.resolve()
    args.out = args.out.resolve()
    if args.out == args.seeds or args.out in args.secret.resolve().parents:
        parser.error("use separate seeds, trace output and oracle secret locations")

    secret = pilot.secret_from_file(args.secret)
    tuple_info = {
        "profile": "ironhorse-m4-map-v1",
        "collector": "no collection invoked by pilot",
        "meter": "ironhorse-meter-10",
        "sqlite": "bundled SQLite 3.45.0 (libsqlite3-sys 0.28.0)",
        "build": "cargo +1.91.1 build --offline --locked --release -p ironhorse-store-sqlite "
                 "--features ironhorse-vm/consensus --example m4_point",
        "slotCeiling": 16_000_000,
        "chunkCeilingBytes": 512 * 1024 * 1024,
    }
    if args.tuple:
        profile = json.loads(args.tuple.read_text(encoding="utf-8"))
        if not isinstance(profile, dict):
            parser.error("--tuple must contain a JSON object")
        tuple_info.update(profile)
    tuple_info.update(artifact="sha256:" + digest(args.exe), storage="native SQLite")
    counters = {
        "configuration": "m4_point JSONL adapter records and wait4; see RUN.md",
        "slotPageRecords": SLOTS_PER_PAGE,
        "incomplete": ["SQLite pager/WAL and cache-hit identities", "logical key comparisons",
                       "retained SQLite row use", "dirty attempts outside traced methods"],
    }
    args.out.mkdir(mode=0o700, parents=True)
    write_json(args.out / "configuration.json", {
        "tuple": tuple_info, "counters": counters, "filesystemCache": "warm; no purge",
        "platform": platform.platform(), "python": platform.python_version(),
        "provenance": "offline clone-and-convert" if args.create else "caller supplied",
    })
    if args.create:
        args.seeds.mkdir(mode=0o700, parents=True, exist_ok=True)
        for size in pilot.SIZES:
            create_seed(args.exe, args.seeds, size, secret)

    ok = True
    for size in pilot.SIZES:
        database, sidecar = paths(args.seeds, size)
        write_json(args.out / f"seed-{size}.provenance.json", {
            "database": {source.name: digest(source) for _, source in seed_files(database)},
            "slots": {sidecar.name: digest(sidecar)},
        })
        owners, pages = payload_slots(sidecar, size)
        with sidecar.open("rb") as slot_pairs:
            for case, key in pilot.probe_inputs(size, secret).items():
                selected = None
                ordinal, remainder = divmod(key - pilot.BASE_KEY, 4)
                if remainder == 0 and 0 <= ordinal < size:
                    slot_pairs.seek(ordinal * SLOT_PAIR.size)
                    selected = SLOT_PAIR.unpack(slot_pairs.read(SLOT_PAIR.size))
                ok &= measure_probe(args, database, size, case, key, tuple_info, counters,
                                    (owners, pages, selected))
        ok &= measure_probe(args, database, size, "plain", 0, tuple_info, counters, ())
    return 0 if ok else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
