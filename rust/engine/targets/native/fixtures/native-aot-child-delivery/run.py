#!/usr/bin/env python3
"""Prepare frozen sources offline and run compiler-free SQLite histories."""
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
import tempfile

FIXTURE = Path(__file__).resolve().parent
COMMON = runpy.run_path(str(FIXTURE.parent / "native-aot-closure-restart" / "run.py"))
ENGINE = COMMON["ENGINE"]
REPO = COMMON["REPO"]
NATIVE_FEATURE = COMMON["NATIVE_FEATURE"]
SQLITE = COMMON["SQLITE"]
MAPPED = ("home", "install", "lexical")
PUBLICATION = "native-publication:fixture-v1:state"
FUNCTIONS_SECTION = 21


def sha(data):
    return hashlib.sha256(data).hexdigest()


def run(consumer, mode, database, atoms, *extra, refused=None):
    outcome = subprocess.run(
        [consumer, mode, database, atoms, *extra],
        env={**os.environ, "RUST_MIN_STACK": "33554432"},
        text=True,
        capture_output=True,
    )
    print(f"{mode} {database.name}", flush=True)
    print(outcome.stdout + outcome.stderr, end="", flush=True)
    if refused is None:
        assert outcome.returncode == 0, f"{mode} exited with {outcome.returncode}"
    else:
        assert outcome.returncode != 0 and refused in outcome.stderr
        assert not any(
            line.startswith(("validated frontier", "invoke raw=", "published frontier"))
            for line in outcome.stdout.splitlines()
        )
    return outcome.stdout


def prepare(atoms, producer):
    for expected, filename in (
        line.split() for line in (FIXTURE / "SHA256SUMS").read_text().splitlines()
    ):
        assert sha((FIXTURE / filename).read_bytes()) == expected, filename
    subprocess.run(
        ["cargo", "test", "--offline", "--locked", "-p", "ironhorse-vm", "--test",
         "native_aot_child_ordinary"],
        cwd=ENGINE,
        env={**os.environ, "IH_CHILD_ORDINARY_DUMP": str(atoms)},
        check=True,
    )
    for name in MAPPED:
        source = (FIXTURE / f"{name}.js").read_text().encode("utf-16le")
        source_path = atoms / f"{name}.utf16le"
        artifact = atoms / f"{name}.aot"
        source_path.write_bytes(source)
        binding = json.loads(subprocess.check_output(
            [producer, "--mapped", source_path, artifact]
        ))
        wire = artifact.read_bytes()
        _, _, _, _, _, _, code_len, symbols_len, metadata_len = struct.unpack_from(
            "<8s4H4I", wire
        )
        assert len(wire) == 64 + code_len + symbols_len + metadata_len
        assert wire[64:64 + code_len] == (atoms / f"{name}.code").read_bytes()
        assert wire[64 + code_len:64 + code_len + symbols_len] == (
            atoms / f"{name}.symbols"
        ).read_bytes()
        assert binding["artifact_sha256"] == sha(wire)
        assert binding["source_utf16le_hex"] == source.hex()
        assert binding["context"] == 1 and binding["entry"] == 0


def logical_checkpoint(database, *, include_publication=False):
    # The two histories mint independent store tokens and publication proofs.
    # Their guest state and allocator records must match byte for byte.
    tables = ("slot_pages", "chunk_exts", "small_sections", "page_edges", "free_segs",
              "edge_pairs", "side_tables")
    if include_publication:
        tables += ("meta",)
    with closing(sqlite3.connect(database)) as conn:
        return tuple(conn.execute(f"SELECT * FROM {table} ORDER BY 1, 2").fetchall()
                     for table in tables)


def substitute_callable_home(database):
    """Change the mapped bump's null FUNC home to a live object in a copy."""
    with closing(sqlite3.connect(database)) as conn:
        control, = conn.execute("SELECT value FROM meta WHERE key = ?", (PUBLICATION,)).fetchone()
        marker = control.index(b"IHCD1") + 5 + 32
        root, _, _, _, _, _, _, _, bump = struct.unpack_from(">9I", control, marker)
        funcs, = conn.execute(
            "SELECT bytes FROM small_sections WHERE id = ?", (FUNCTIONS_SECTION,)
        ).fetchone()
        funcs = bytearray(funcs)
        offset = 0

        def u32():
            nonlocal offset
            value, = struct.unpack_from(">I", funcs, offset)
            offset += 4
            return value

        for _ in range(u32()):
            width = u32()
            offset += width
        for _ in range(u32()):
            owner = u32()
            has_body = funcs[offset]
            assert has_body in (0, 1)
            offset += 1 + (20 if has_body else 0)
            closures = u32()
            assert closures != 0xffffffff
            name = u32()
            offset += name + 9
            home_offset = offset
            home = u32()
            offset += 1
            if owner == bump:
                assert home == 0xffffffff
                struct.pack_into(">I", funcs, home_offset, root)
                conn.execute(
                    "UPDATE small_sections SET bytes = ? WHERE id = ?",
                    (funcs, FUNCTIONS_SECTION),
                )
                conn.commit()
                return
        raise AssertionError("selected bump absent from FUNC")


def main():
    tree = subprocess.check_output(
        ["cargo", "tree", "--offline", "--locked", "--no-default-features", "-e",
         "normal,build", "-p", SQLITE, NATIVE_FEATURE],
        cwd=REPO,
        text=True,
    )
    assert all(package not in tree for package in ("ironhorse-compile", "ironhorse-runtime", "xsnap"))
    producer = COMMON["build"](ENGINE, "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = COMMON["build"](REPO, SQLITE, "ih_aot_child_restart", NATIVE_FEATURE)

    with tempfile.TemporaryDirectory() as scratch:
        atoms = Path(scratch)
        prepare(atoms, producer)
        uninterrupted = atoms / "uninterrupted.sqlite"
        disk = atoms / "restart.sqlite"
        reference = run(consumer, "uninterrupted", uninterrupted, atoms)
        invocation, = (line for line in reference.splitlines() if line.startswith("invoke raw="))
        raw, whole = re.search(r"raw=([0-9]+) whole=([0-9]+)", invocation).groups()
        run(consumer, "publish", disk, atoms)
        before = logical_checkpoint(disk, include_publication=True)
        run(consumer, "refusals", disk, atoms)
        run(consumer, "authority", disk, atoms)
        for mode in ("missing-grant", "missing-catalog"):
            run(consumer, mode, disk, atoms, refused="incompatible native publication profile")
        assert before == logical_checkpoint(disk, include_publication=True)

        wrong_home = atoms / "wrong-home.sqlite"
        with (
            closing(sqlite3.connect(disk)) as original,
            closing(sqlite3.connect(wrong_home)) as copy,
        ):
            original.backup(copy)
        substitute_callable_home(wrong_home)
        before_corrupt = logical_checkpoint(wrong_home, include_publication=True)
        run(consumer, "resume", wrong_home, atoms, whole, raw,
            refused="callable has incompatible runtime metadata")
        assert before_corrupt == logical_checkpoint(wrong_home, include_publication=True)

        restored = run(consumer, "resume", disk, atoms, whole, raw)
        assert invocation in restored.splitlines()
        assert "short delivery refused Err(Fuel" in restored
        assert "published frontier=2" in restored
        inspected = run(consumer, "inspect", disk, atoms)
        assert "inspected frontier=2" in inspected
        assert logical_checkpoint(uninterrupted) == logical_checkpoint(disk)
        run(consumer, "second", atoms / "second.sqlite", atoms)


if __name__ == "__main__":
    main()
