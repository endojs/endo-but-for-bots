#!/usr/bin/env python3
"""Build and independently check the fresh-process native closure acceptance gate."""

import argparse
import csv
import hashlib
import io
import json
from pathlib import Path
import struct
import subprocess
import tarfile
import tempfile

FIXTURE = Path(__file__).resolve().parent
NATIVE = FIXTURE.parents[1]
ENGINE = NATIVE.parents[1]
PACKETS = NATIVE / "evidence/m5"
ENTRY = struct.Struct("<II6H")
CAPTURE = struct.Struct("<HHBBH")
RECEIPTS = {
    "literal": (7, 476440, 4),
    "arrow": (7, 1199640, 14),
    "capture7": (809, 3857008, 53),
    "capture19": (2021, 3857008, 53),
    "shared12": (1314, 6186712, 87),
    "distinct-cells": (5566, 4971656, 70),
    "arrow-arithmetic": (53, 1461792, 18),
}
BRIDGE_CASES = {"distinct-cells", "arrow-arithmetic"}
ARCHIVES = {
    "captures.tar.xz": "209cc6ef006ca6f459ef3bab1e34a52db291d280982e8966374fc60ca1dab920",
    "closure-execution.tar.xz": "dead23d7ff23f91c67f0b6ccc5e6291849fae2be1f65b927810330c185b4de0c",
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read(archive, name):
    with archive.extractfile(name) as member:
        return member.read()


def rows(archive, name):
    table = read(archive, f"closure-golden/{name}.tsv").decode("ascii")
    return list(csv.DictReader(io.StringIO(table), delimiter="\t"))


def metadata(entries, captures):
    return b"".join([
        struct.pack("<4H", len(entries), len(captures), 0, 0),
        *(ENTRY.pack(*entry) for entry in entries),
        *(CAPTURE.pack(*capture) for capture in captures),
    ])


def materialize():
    for name, expected in ARCHIVES.items():
        assert sha((PACKETS / name).read_bytes()) == expected, name
    with (
        tarfile.open(PACKETS / "captures.tar.xz") as captures,
        tarfile.open(PACKETS / "closure-execution.tar.xz") as bridge,
    ):
        entries = rows(bridge, "entries")
        caps = rows(bridge, "captures")
        cases = {}
        for name, receipt in RECEIPTS.items():
            archive, path = (
                (bridge, f"closure-bridge/observed/{name}") if name in BRIDGE_CASES
                else (captures, f"observed/{name}")
            )
            entry_rows = [
                list(map(int, list(row.values())[2:])) for row in entries if row["case"] == name
            ]
            capture_rows = [
                [int(row["owner"]), int(row["source"]), int(row["kind"]), 0, int(row["source_slot"])]
                for row in caps if row["case"] == name
            ]
            cases[name] = (
                read(archive, f"{path}/subject.utf16le"),
                sha(read(archive, f"{path}/code.bin")),
                sha(read(archive, f"{path}/symbols.bin")),
                metadata(entry_rows, capture_rows),
                receipt,
            )
        boot = tuple(
            read(bridge, f"closure-bridge/current/boot/{atom}.bin")
            for atom in ("code", "symbols")
        )
        legacy = read(captures, "observed/literal/producer.aot")

    for line in (FIXTURE / "holdout.sha256").read_text().splitlines():
        expected, name = line.split("  ")
        assert sha((FIXTURE / name).read_bytes()) == expected, name
    holdout = json.loads((FIXTURE / "holdout.json").read_bytes())
    source = (FIXTURE / "holdout.js").read_bytes()
    assert sha(source) == holdout["source_sha256"]
    cases["holdout"] = (
        source.decode("utf-8").encode("utf-16le"),
        holdout["code_sha256"],
        holdout["symbols_sha256"],
        metadata(holdout["entries"], holdout["captures"]),
        tuple(holdout[key] for key in ("result", "raw", "dispatches")),
    )
    return cases, boot, legacy


def build(output, package, name, features):
    args = [
        "cargo", "build", "--offline", "--locked", "--no-default-features",
        "--target-dir", str(ENGINE / "target" / f"closure-acceptance-{name}"),
        "-p", package, "--bin", name, "--message-format=json-render-diagnostics",
        *features,
    ]
    with (output / f"{name}.jsonl").open("wb") as stdout, (output / f"{name}.log").open("wb") as stderr:
        subprocess.run(args, cwd=ENGINE, stdout=stdout, stderr=stderr, check=True)
    messages = [json.loads(line) for line in (output / f"{name}.jsonl").read_bytes().splitlines()]
    assert messages[-1] == {"reason": "build-finished", "success": True}
    artifacts = [msg for msg in messages if msg["reason"] == "compiler-artifact"]
    binary, = (
        Path(msg["executable"]) for msg in artifacts
        if msg["executable"] and msg["target"]["name"] == name and msg["target"]["kind"] == ["bin"]
    )
    dependencies = sorted({
        (msg["target"]["name"], ",".join(sorted(msg["features"])))
        for msg in artifacts if "lib" in msg["target"]["kind"]
    })
    info = {"sha256": sha(binary.read_bytes()), "libraries": dependencies, "command": args}
    return binary, info, artifacts


def build_ordinary(artifacts):
    rlibs = {}
    for name in ("ironhorse_compile", "ironhorse_vm"):
        rlibs[name], = (
            Path(file) for msg in artifacts if msg["target"]["name"] == name
            for file in msg["filenames"] if file.endswith(".rlib")
        )
    # Link directly to the exact Cargo-resolved libraries of the separate producer build.
    binary = rlibs["ironhorse_vm"].parent.parent / "closure_ordinary"
    args = [
        "rustc", "--edition=2021", "-L", f"dependency={rlibs['ironhorse_vm'].parent}",
        *(flag for name, file in rlibs.items() for flag in ("--extern", f"{name}={file}")),
        str(FIXTURE / "ordinary.rs"), "-o", str(binary),
    ]
    subprocess.run(args, cwd=ENGINE, check=True)
    return binary, {"sha256": sha(binary.read_bytes()), "command": args}


def check_ordinary(binary, directory, case, boot):
    source, code_sha, symbols_sha, _, (result, raw, dispatches) = case
    source_path = directory / "source.js"
    source_path.write_bytes(source.decode("utf-16le").encode("utf-8"))
    reply = subprocess.check_output([binary, source_path, directory], cwd=directory, timeout=20)
    first_line, *_ = reply.decode().splitlines()
    assert first_line.startswith(f"result={result} raw={raw} dispatches={dispatches} "), first_line
    assert sha((directory / "code.bin").read_bytes()) == code_sha
    assert sha((directory / "symbols.bin").read_bytes()) == symbols_sha
    assert tuple((directory / f"boot.{atom}").read_bytes() for atom in ("code", "symbols")) == boot
    return reply


def invoke(binary, directory, args):
    reply = subprocess.run(
        [binary, *args], cwd=directory, capture_output=True, check=True, timeout=20,
    )
    assert not reply.stderr, (binary.name, reply.stderr)
    return json.loads(reply.stdout)


def validate_envelope(wire, source, code_sha, symbols_sha, expected_metadata):
    tag, version, profile, goal, reserved, features, code_len, sym_len, meta_len = (
        struct.unpack_from("<8s4H4I", wire)
    )
    assert (tag, version, profile, goal, reserved, features) == (b"IHAOT001", 1, 2, 1, 0, 0)
    symbol_start = 64 + code_len
    metadata_start = symbol_start + sym_len
    assert len(wire) == metadata_start + meta_len
    identity = b"IH-AOT-TRIAL-SOURCE\0" + struct.pack("<3HI", 2, 1, 2, len(source) // 2)
    assert wire[32:64].hex() == sha(identity + source), "source context digest"
    assert sha(wire[64:symbol_start]) == code_sha, "ordinary unlinked code"
    assert sha(wire[symbol_start:metadata_start]) == symbols_sha, "ordinary symbol atom"
    assert wire[metadata_start:] == expected_metadata, "independent entry and capture rows"
    return metadata_start


def admit(loader, directory, wire, source, *, limits=(), request=None, binding=None):
    artifact = directory / "input.aot"
    artifact.write_bytes(wire)
    before = set(directory.iterdir())
    result = invoke(loader, directory, [
        "admit-closure", artifact, directory / "boot.code", directory / "boot.symbols",
        sha(wire) if binding is None else binding, source.hex(),
        source.hex() if request is None else request.hex(), *map(str, limits),
    ])
    assert set(directory.iterdir()) == before and artifact.read_bytes() == wire
    return result


def same_fields(actual, expected):
    assert actual.keys() == expected.keys(), (actual, expected)
    for key, value in expected.items():
        assert type(actual[key]) is type(value) and actual[key] == value, (key, actual, expected)


def refused(verdict, catalog_raw=0):
    return {"verdict": verdict, "executed": False, "catalog_raw": catalog_raw}


def check_case(compiler, loader, directory, case, legacy):
    source, code_sha, symbols_sha, expected_metadata, (result, raw, dispatches) = case
    (directory / "source.utf16le").write_bytes(source)
    artifact = directory / "fresh.aot"
    binding = invoke(compiler, directory, ["source.utf16le", artifact])
    wire = artifact.read_bytes()
    catalog_raw = 16 + 16 * (len(source) // 2)
    same_fields(binding, {
        "context": 2, "source_utf16le_hex": source.hex(),
        "artifact_sha256": sha(wire), "entry": 0, "verifier_profile": "IH-AOT-CLOSURE-1",
    })
    metadata_start = validate_envelope(wire, source, code_sha, symbols_sha, expected_metadata)

    reply = admit(loader, directory, wire, source)
    work, scratch = (reply[key] for key in ("verifier_work", "verifier_scratch"))
    assert type(work) is int and len(wire) <= work <= 1048576
    assert type(scratch) is int and 0 < scratch <= 8388608
    same_fields(reply, {
        "verdict": "ok", "executed": True, "result": result, "raw": raw, "dispatches": dispatches,
        "canonical_sha256": sha(wire), "catalog_raw": catalog_raw,
        "verifier_work": work, "verifier_scratch": scratch,
    })
    checks = {"admitted": reply, "code_sha256": code_sha, "symbols_sha256": symbols_sha}
    for name, limits, expected in [
        ("exact", (work, scratch), reply),
        ("one_less_work", (work - 1, scratch), refused("limit")),
        ("one_less_scratch", (work, scratch - 1), refused("limit")),
    ]:
        checked = admit(loader, directory, wire, source, limits=limits)
        same_fields(checked, expected)
        checks[name] = checked

    if legacy is not None:
        (directory / "legacy.aot").write_bytes(legacy)
        legacy_reply = invoke(loader, directory, ["admit", "legacy.aot"])
        same_fields(legacy_reply, {
            "verdict": "ok", "executed": True, "result": 7, "canonical_sha256": sha(legacy),
        })
        checks["legacy"] = legacy_reply
    return checks, wire, metadata_start


def check_holdout(loader, directory, wire, metadata_start, source):
    entry_two = metadata_start + 8 + 2 * ENTRY.size
    first_capture = metadata_start + 8 + 5 * ENTRY.size
    checks = {}
    for name, offset, replacement in [
        # Entry 2 is constructed, then never called.
        ("uncalled_entry_end", entry_two + 4, struct.pack("<I", 51)),
        ("uncalled_lexical_parent", entry_two + 8, struct.pack("<H", 0)),
        ("uncalled_capture_source_slot", first_capture + 6, struct.pack("<H", 1)),
        ("imported_capture_kind", first_capture + 2 * CAPTURE.size + 4, b"\x00"),
        ("call_operand", 64 + 95, b"\x01"),
        # Replace the uncalled entry's same-width GET_CLOSURE with RUN_1 0.
        ("uncalled_call_markers", 64 + 45, b"\xab\x00"),
    ]:
        varied = wire[:offset] + replacement + wire[offset + len(replacement):]
        assert varied != wire
        # Present a matching artifact ID to reach shape verification.
        checked = admit(loader, directory, varied, source)
        same_fields(checked, refused("malformed"))
        checks[name] = checked
    for name, overrides in [
        ("catalog_wrong_id", {"binding": "0" * 64}),
        ("catalog_wrong_source", {"request": b"x\x00" + source[2:]}),
    ]:
        checked = admit(loader, directory, wire, source, **overrides)
        same_fields(checked, refused("authority", 16 + 16 * (len(source) // 2)))
        checks[name] = checked
    return checks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new evidence directory")
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    cases, boot, legacy = materialize()

    compiler, compiler_info, artifacts = build(
        output, "ironhorse-runtime", "ih_aot_closure_compile", ["--features", "ironhorse-vm/consensus"]
    )
    loader, loader_info, _ = build(output, "ironhorse-vm", "ih_aot_loader", ["--features", "consensus"])
    ordinary, ordinary_info = build_ordinary(artifacts)
    compiler_names = {name for name, _ in compiler_info["libraries"]}
    loader_names = {name for name, _ in loader_info["libraries"]}
    assert {"ironhorse_compile", "ironhorse_runtime"} <= compiler_names
    assert not {"ironhorse_compile", "ironhorse_runtime", "ironhorse_262", "xs_oracle", "xsnap"} & loader_names
    assert ("ironhorse_vm", "consensus,deterministic-math") in loader_info["libraries"]
    assert any(name == "libm" and "force-soft-floats" in flags
               for name, flags in loader_info["libraries"])
    assert compiler_info["sha256"] != loader_info["sha256"]

    results = {}
    for name, case in cases.items():
        with tempfile.TemporaryDirectory(prefix=f"closure-{name}-") as temp:
            directory = Path(temp)
            ordinary_reply = check_ordinary(ordinary, directory, case, boot)
            (output / f"{name}.ordinary.txt").write_bytes(ordinary_reply)
            checks, wire, metadata_start = check_case(
                compiler, loader, directory, case, legacy if name == "literal" else None
            )
            if name == "holdout":
                checks["mutations"] = check_holdout(loader, directory, wire, metadata_start, case[0])
            results[name] = checks
            (output / f"{name}.aot").write_bytes(wire)
            print(f"PASS {name} {json.dumps(checks['admitted'], sort_keys=True)}")
    for key, command in [
        ("revision", ["git", "rev-parse", "HEAD"]),
        ("rustc", ["rustc", "--version"]),
        ("cargo", ["cargo", "--version"]),
    ]:
        results[key] = subprocess.check_output(command, cwd=ENGINE, text=True).strip()
    results["builds"] = {
        "compiler": compiler_info, "loader": loader_info, "ordinary": ordinary_info,
    }
    (output / "results.json").write_text(json.dumps(results, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
