#!/usr/bin/env python3
"""Generate the Rust case tables from a local Unicode 16.0.0 UCD.zip.

From the PigIron root, run:
    python3 targets/rust/generate-regexp-case-data.py /path/to/UCD.zip
See spec/registries/regexp-unicode-16.md for the extraction and output contract.
"""

import argparse
from collections import defaultdict
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

ARCHIVE_DIGEST = "c86dd81f2b14a43b0cc064aa5f89aa7241386801e35c59c7984e579832634eb2"
MEMBER_DIGESTS = {
    "CaseFolding.txt": "6f1f9c588eb4a5c718d9e8f93b782685e5c7fec872cf05e8e6878053599e09bb",
    "UnicodeData.txt": "ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f",
    "SpecialCasing.txt": "8d5de354eef79f2395a54c9c7dcebbaf3d30fc962d0f85611ea97aa973a0c451",
}


def verify_digest(name, data, expected):
    actual = sha256(data).hexdigest()
    if actual != expected:
        raise ValueError(f"{name}: expected SHA-256 {expected}, found {actual}")


def read_members(path):
    data = path.read_bytes()
    verify_digest("UCD.zip", data, ARCHIVE_DIGEST)
    members = {}
    with ZipFile(BytesIO(data)) as archive:
        for name, digest in MEMBER_DIGESTS.items():
            member = archive.read(name)
            verify_digest(name, member, digest)
            members[name] = member.decode("utf-8")
    return members


def fields(data):
    for line in data.splitlines():
        record = line.split("#", 1)[0].strip()
        if record:
            yield [field.strip() for field in record.split(";")]


def code_points(field):
    return tuple(int(part, 16) for part in field.split())


def unicode_folding(case_folding):
    mapping = {}
    for source, status, destination, _ in fields(case_folding):
        if status in {"C", "S"}:
            source = int(source, 16)
            (destination,) = code_points(destination)
            if source in mapping:
                raise ValueError(f"duplicate simple case-fold source U+{source:04X}")
            mapping[source] = destination
    return mapping


def unit_uppercase(unicode_data, special_casing):
    uppercase = {
        int(row[0], 16): (int(row[12], 16),)
        for row in fields(unicode_data)
        if row[12]
    }
    locale_neutral_conditions = []
    for row in fields(special_casing):
        source = int(row[0], 16)
        destination = code_points(row[3])
        condition = row[4]
        if not condition:
            uppercase[source] = destination
        elif condition.split()[0] not in {"az", "lt", "tr"}:
            locale_neutral_conditions.append((source, condition, destination))

    if locale_neutral_conditions != [(0x03A3, "Final_Sigma", (0x03A3,))]:
        raise ValueError("unexpected locale-neutral conditional casing")
    if uppercase.get(0x03A3, (0x03A3,)) != (0x03A3,):
        raise ValueError("Final_Sigma changes default uppercase")

    mapping = {}
    for source, destination in uppercase.items():
        if source <= 0xFFFF and len(destination) == 1:
            (target,) = destination
            if target <= 0xFFFF and (source < 0x80 or target >= 0x80):
                mapping[source] = target
    return mapping


def table_rows(mapping, domain_end, expected_rows, expected_groups):
    forward = sorted(
        (source, target) for source, target in mapping.items() if source != target
    )
    groups = defaultdict(list)
    for source, target in forward:
        if not (0 <= source <= domain_end and 0 <= target <= domain_end):
            raise ValueError("mapping exceeds its domain")
        if mapping.get(target, target) != target:
            raise ValueError(f"noncanonical representative U+{target:04X}")
        groups[target].append(source)

    reverse = [
        (target, sorted([target, *sources]))
        for target, sources in sorted(groups.items())
    ]
    if (len(forward), len(reverse), max(len(group) for _, group in reverse)) != (
        expected_rows,
        expected_groups,
        4,
    ):
        raise ValueError("unexpected case table sizes")
    return forward, reverse


def rust_table(mode, forward, reverse):
    yield f"pub(super) static {mode}_FORWARD: Forward = &["
    for source, target in forward:
        yield f"    (0x{source:04X}, 0x{target:04X}),"
    yield "];"
    yield ""
    yield f"pub(super) static {mode}_REVERSE: Reverse = &["
    for target, group in reverse:
        members = [f"0x{member:04X}" for member in group] + ["0"] * (4 - len(group))
        yield f"    (0x{target:04X}, {len(group)}, [{', '.join(members)}]),"
    yield "];"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path(__file__).resolve().parents[2]
        / "gen/regexp-case-data/src/tables.rs",
    )
    args = parser.parse_args()

    members = read_members(args.archive)
    unit = unit_uppercase(members["UnicodeData.txt"], members["SpecialCasing.txt"])
    unicode = unicode_folding(members["CaseFolding.txt"])
    lines = [
        "// Generated by targets/rust/generate-regexp-case-data.py.",
        "// Unicode License V3 notice: src/syntax/UNICODE-LICENSE.txt in PigIron.",
        "",
        "use super::{Forward, Reverse};",
        "",
        "// req: RECASE-DATA-1",
        *rust_table("UNIT", *table_rows(unit, 0xFFFF, 1166, 1141)),
        "",
        *rust_table("UNICODE", *table_rows(unicode, 0x10FFFF, 1484, 1454)),
        "",
    ]
    args.output.write_bytes("\n".join(lines).encode("ascii"))


if __name__ == "__main__":
    main()
