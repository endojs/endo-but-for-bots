#!/usr/bin/env python3
"""Fingerprint ECMA-262 u-mode Unicode 16.0.0 property membership.

Input files are the Unicode 16.0.0 UCD.zip and the ECMA-262 16th-edition
table-binary-unicode-properties.html from the repository's pinned source.
This verifier uses no generated PigIron data or dependencies.
"""

import argparse
from collections import defaultdict
import hashlib
from itertools import groupby
from pathlib import Path
import re
import struct
from zipfile import ZipFile


LIMIT = 0x110000
UCD_SHA256 = "c86dd81f2b14a43b0cc064aa5f89aa7241386801e35c59c7984e579832634eb2"
TABLE_SHA256 = "a839144ad1c169dbb94d103f94652214d1d680559dacd429f69e570124ce66fb"
NONBINARY_TABLE_SHA256 = "65557792e43d2f439f8f80674f25e37dff23c14eac0db4e35d231132237c940c"


def rows(archive, name):
    for line in archive.read(name).decode("utf-8").splitlines():
        data, _, comment = line.partition("#")
        if data.strip():
            yield [field.strip() for field in data.split(";")], comment.strip()


def interval(field):
    first, _, last = field.partition("..")
    return int(first, 16), int(last or first, 16)


def normalized(intervals):
    result = []
    for first, last in sorted(intervals):
        if result and first <= result[-1][1] + 1:
            result[-1] = result[-1][0], max(last, result[-1][1])
        else:
            result.append((first, last))
    return result


def runs(values):
    """Enumerate inclusive ranges of equal values over a full codespace."""
    first = 0
    for value, run in groupby(values):
        end = first + sum(1 for _ in run)
        yield value, (first, end - 1)
        first = end
    assert first == LIMIT


def general_categories(archive):
    values = ["Cn"] * LIMIT
    first = None
    for (point, name, category, *_), _ in rows(archive, "UnicodeData.txt"):
        code = int(point, 16)
        if name.endswith(", First>"):
            assert first is None
            first = code, category
        elif name.endswith(", Last>"):
            assert first is not None and first[1] == category
            values[first[0]:code + 1] = [category] * (code + 1 - first[0])
            first = None
        else:
            assert first is None
            values[code] = category
    assert first is None

    atoms = defaultdict(list)
    for category, span in runs(values):
        atoms[category].append(span)
    extracted = defaultdict(list)
    for (span, category), _ in rows(archive, "extracted/DerivedGeneralCategory.txt"):
        extracted[category].append(interval(span))
    assert atoms == {category: normalized(spans) for category, spans in extracted.items()}

    categories = {}
    for (family, short, long, *_), comment in rows(archive, "PropertyValueAliases.txt"):
        if family == "gc":
            components = (
                [name.strip() for name in comment.split("|")]
                if "|" in comment else [short]
            )
            categories[long] = normalized(span for name in components for span in atoms[name])
    assigned = [span for category, span in runs(values) if category != "Cn"]
    return categories, normalized(assigned)


def scripts(archive):
    aliases = {}
    for (family, short, long, *other), _ in rows(archive, "PropertyValueAliases.txt"):
        if family == "sc":
            aliases.update((alias, long) for alias in (short, long, *other))
    names = set(aliases.values())
    values = [aliases["Zzzz"]] * LIMIT
    for (span, name), _ in rows(archive, "Scripts.txt"):
        first, last = interval(span)
        values[first:last + 1] = [aliases[name]] * (last + 1 - first)

    script = {name: [] for name in names}
    for name, span in runs(values):
        script[name].append(span)
    singleton = {name: (name,) for name in names}
    extensions = [singleton[name] for name in values]
    for (span, names_in_extension), _ in rows(archive, "ScriptExtensions.txt"):
        first, last = interval(span)
        override = tuple(aliases[name] for name in names_in_extension.split())
        extensions[first:last + 1] = [override] * (last + 1 - first)
    script_extensions = {name: [] for name in names}
    for names_in_extension, span in runs(extensions):
        for name in names_in_extension:
            script_extensions[name].append(span)
    return script, {name: normalized(spans) for name, spans in script_extensions.items()}


def ecma_aliases(table):
    aliases = {}
    for row in re.findall(r"<tr>(.*?)</tr>", table, re.DOTALL):
        entries = re.findall(r"`([A-Za-z_]+)`", row)
        if len(entries) == 2:
            canonical = entries[1]
        if entries:
            aliases[entries[0]] = canonical
    return aliases


def binary_properties(archive, aliases, assigned):
    names = set(aliases.values())
    values = defaultdict(list)
    files = (
        "PropList.txt",
        "DerivedCoreProperties.txt",
        "DerivedNormalizationProps.txt",
        "extracted/DerivedBinaryProperties.txt",
        "emoji/emoji-data.txt",
    )
    for name in files:
        for (span, prop, *_), _ in rows(archive, name):
            if prop in names:
                values[prop].append(interval(span))
    assert names - values.keys() == {"Any", "ASCII", "Assigned"}
    mirrored = [
        interval(fields[0])
        for fields, _ in rows(archive, "UnicodeData.txt")
        if fields[9] == "Y"
    ]
    assert normalized(mirrored) == normalized(values["Bidi_Mirrored"])
    values.update(Any=[(0, LIMIT - 1)], ASCII=[(0, 0x7F)], Assigned=assigned)
    return {name: normalized(spans) for name, spans in values.items()}


def enumerated_aliases(archive, family):
    aliases = {}
    long_to_short = {}
    for (name, short, long, *other), _ in rows(archive, "PropertyValueAliases.txt"):
        if name == family:
            aliases.update((alias, short) for alias in (short, long, *other))
            long_to_short[long] = short
    return aliases, long_to_short


def registry_report(label, aliases, memberships=None):
    digest = hashlib.sha256()
    for alias, canonical in sorted(aliases.items()):
        digest.update(f"{alias}\t{canonical}\n".encode("ascii"))
    print(label, len(set(aliases.values())), len(aliases), digest.hexdigest(), end="")
    if memberships is not None:
        digest = hashlib.sha256()
        for name, spans in sorted(memberships.items()):
            digest.update(f"{name}\t{len(spans)}\n".encode("ascii"))
            for first, last in spans:
                digest.update(f"{first:06X}\t{last:06X}\n".encode("ascii"))
        print("", sum(map(len, memberships.values())), digest.hexdigest(), end="")
    print()


def fingerprint(families):
    """Hash the ASCII domain tag, then the count and normalized set records.

    After the NUL-terminated tag, integers use big-endian binary encoding.
    A u32 record count precedes records by family (binary, gc, sc, scx) and
    then ASCII canonical long name. Each record contains the u8 family
    index, u16 length and ASCII name, u32 interval count, and pairs of u32
    inclusive endpoints. Intervals are sorted, disjoint and nonadjacent.
    """
    digest = hashlib.sha256(b"pigiron-ucd16-properties-v1\0")
    digest.update(struct.pack(">I", sum(map(len, families))))
    for family, properties in enumerate(families):
        for name, spans in sorted(properties.items()):
            name_bytes = name.encode("ascii")
            digest.update(struct.pack(">BH", family, len(name_bytes)))
            digest.update(name_bytes)
            digest.update(struct.pack(">I", len(spans)))
            for first, last in spans:
                assert 0 <= first <= last < LIMIT
                digest.update(struct.pack(">II", first, last))
    return digest.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ucd", type=Path, help="pinned Unicode 16.0.0 UCD.zip")
    parser.add_argument("table", type=Path, help="pinned ECMA-262 binary property table")
    parser.add_argument("--expect", help="fail if the membership SHA-256 differs")
    parser.add_argument("--registry", type=Path, metavar="NONBINARY_TABLE",
                        help="also print registry fingerprints using the pinned ECMA-262 nonbinary table")
    args = parser.parse_args()
    inputs = [(args.ucd, UCD_SHA256), (args.table, TABLE_SHA256)]
    if args.registry:
        inputs.append((args.registry, NONBINARY_TABLE_SHA256))
    for file, expected in inputs:
        if hashlib.sha256(file.read_bytes()).hexdigest() != expected:
            parser.error(f"wrong source SHA-256 for {file}; expected {expected}")
    binary_aliases = ecma_aliases(args.table.read_text(encoding="utf-8"))
    with ZipFile(args.ucd) as archive:
        gc, assigned = general_categories(archive)
        sc, scx = scripts(archive)
        binary = binary_properties(archive, binary_aliases, assigned)
        if args.registry:
            gc_aliases, gc_short = enumerated_aliases(archive, "gc")
            sc_aliases, sc_short = enumerated_aliases(archive, "sc")
            names = ecma_aliases(args.registry.read_text(encoding="utf-8"))
            registry_report("binary", binary_aliases, binary)
            registry_report("nonbinary", names)
            registry_report("gc", gc_aliases, {gc_short[key]: spans for key, spans in gc.items()})
            registry_report("sc", sc_aliases, {sc_short[key]: spans for key, spans in sc.items()})
            registry_report("scx", sc_aliases, {sc_short[key]: spans for key, spans in scx.items()})
    families = binary, gc, sc, scx
    assert tuple(map(len, families)) == (53, 38, 172, 172)
    actual = fingerprint(families)
    print(actual)
    if args.expect is not None and actual != args.expect:
        parser.error(f"membership hash differs from expected {args.expect}")


if __name__ == "__main__":
    main()
