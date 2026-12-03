#!/usr/bin/env python3
"""Generate the standalone RegExp property tables from verified primary inputs.

From the PigIron root, pass a local Unicode 16 UCD.zip and a directory holding
the raw ECMAScript table HTML files at the pinned revision:

    python3 targets/rust/generate-regexp-property-data.py UCD.zip ECMA262_DIR

The registry in spec/registries/regexp-unicode-properties-16.md records the
provenance and independent fingerprints. Generation uses only Python's standard
library and performs no network access.
"""

import argparse
from collections import defaultdict
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree
from zipfile import ZipFile

LAST_CODE_POINT = 0x10FFFF
ARCHIVE_DIGEST = "c86dd81f2b14a43b0cc064aa5f89aa7241386801e35c59c7984e579832634eb2"
UCD_DIGESTS = {
    "PropertyAliases.txt": "33a9f2266ad6b8e8de05c0ea3dfac411ac62cf8839ff1c94057471e4c5f6a2b3",
    "PropertyValueAliases.txt": "440fd3e5460b9bfe31da67b6f923992e1989d31fe2ed91e091c4b8f8e2620bf9",
    "PropList.txt": "53d614508e2a0b2305a8aa21cd60d993de9326cdf65993660dfcce4503548583",
    "DerivedCoreProperties.txt": "39d35161f2954497f69e08bdb9e701493f476a3d30222de20028feda36c1dabd",
    "DerivedNormalizationProps.txt": "4d4c03892dea9146d674b686e495df2d55a28d071ac474041d73518f887abddc",
    "extracted/DerivedBinaryProperties.txt": "1ed4d4791c0e34fcad4dfcb5dd4c4122e16428241b75452f05d780ffa661f89d",
    "emoji/emoji-data.txt": "f1365a5173eee18e1f98b240cdc492e84a25f1ce7e0c9d1094eb29c41a22696a",
    "extracted/DerivedGeneralCategory.txt": "7676ab755a41ef82108460238569e60ad65c191ddafe61b36c6765ec1353f293",
    "UnicodeData.txt": "ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f",
    "Scripts.txt": "9e88f0a677df47311106340be8ede2ecdacd9c1c931831218d2be6d5508e0039",
    "ScriptExtensions.txt": "049117ce26b9769fe2749b06eef51a50a89faef4a97764dd2d81daa715980700",
}
ECMA_DIGESTS = {
    "table-nonbinary-unicode-properties.html": "65557792e43d2f439f8f80674f25e37dff23c14eac0db4e35d231132237c940c",
    "table-binary-unicode-properties.html": "a839144ad1c169dbb94d103f94652214d1d680559dacd429f69e570124ce66fb",
}
BINARY_SOURCES = {
    "PropList.txt": 24,
    "DerivedCoreProperties.txt": 18,
    "DerivedNormalizationProps.txt": 1,
    "extracted/DerivedBinaryProperties.txt": 1,
    "emoji/emoji-data.txt": 6,
}
ALIAS_DIGESTS = {
    "binary": "95dee8f00be5b1f9bda1434ac5a0eb8b3954692aff89c1d8f919b360ef9e08fc",
    "family": "fd104d50878fb6e403af9971d952b7ba31c9974bbbea747681b2448282dad5c5",
    "category": "10c31647a24072441ea4b6a23460761bcfea72c1699900b51c8f19135a74bd2a",
    "script": "93899de081c793b577482eb97b82cb7fb09596c47d0350d5bc3ab51e7948c807",
}
RANGE_DIGESTS = {
    "binary": "c8053b4c51e7c49fdc50fa5837b47cb7e8016075635e18dfff6d5252ce553e2d",
    "category": "08a6a70c1c374905657e6c7d909059bd475ca8b0f6131043a5a8c5b77b115ed1",
    "script": "e369ce2b832156d673f13120f48febe945c91b191f2701f607b8fbc9aee00089",
    "extensions": "ef94ab4e55f8da4d110ba203193090a6ac8de0673a3e82b3572243f913b82a45",
}


def verify(name, data, expected):
    actual = sha256(data).hexdigest()
    if actual != expected:
        raise ValueError(f"{name}: expected SHA-256 {expected}, found {actual}")
    return data


def records(text):
    for line in text.splitlines():
        record = line.partition("#")[0].strip()
        if record:
            yield [field.strip() for field in record.split(";")]


def interval(text):
    first, _, last = text.partition("..")
    first, last = int(first, 16), int(last or first, 16)
    if not 0 <= first <= last <= LAST_CODE_POINT:
        raise ValueError(f"invalid code point interval {text}")
    return first, last


def normalize(ranges):
    merged = []
    for first, last in sorted(ranges):
        if merged and first <= merged[-1][1] + 1:
            previous_first, previous_last = merged[-1]
            merged[-1] = (previous_first, max(previous_last, last))
        else:
            merged.append((first, last))
    return tuple(merged)


def complement(ranges):
    first = 0
    for low, high in ranges:
        if first < low:
            yield first, low - 1
        first = high + 1
    if first <= LAST_CODE_POINT:
        yield first, LAST_CODE_POINT


def intersection(left, right):
    right = iter(right)
    other = next(right, None)
    for low, high in left:
        while other is not None and other[0] <= high:
            other_low, other_high = other
            if low <= other_high:
                yield max(low, other_low), min(high, other_high)
            if other_high > high:
                break
            other = next(right, None)


def grouped_ranges(rows):
    groups = defaultdict(list)
    for bounds, key, *_ in rows:
        groups[key].append(interval(bounds))
    return groups


def put_alias(aliases, name, canonical):
    if aliases.setdefault(name, canonical) != canonical:
        raise ValueError(f"ambiguous alias {name}")


def ecma_aliases(xml):
    aliases = {}
    canonical = None
    remaining = 0
    for row in ElementTree.fromstring(xml).iter("tr"):
        cells = row.findall("td")
        if not cells:
            continue
        if len(cells) == 2 and remaining == 0:
            canonical = "".join(cells[1].itertext()).strip().strip("`")
            remaining = int(cells[1].get("rowspan", "1"))
        elif len(cells) != 1 or remaining <= 0:
            raise ValueError("invalid ECMAScript property table rowspan")
        spelling = "".join(cells[0].itertext()).strip().strip("`")
        put_alias(aliases, spelling, canonical)
        remaining -= 1
    if remaining != 0:
        raise ValueError("incomplete ECMAScript property table rowspan")
    return aliases


def value_aliases(text, family):
    aliases = {}
    for name, short, *values in records(text):
        if name == family:
            for spelling in [short, *values]:
                put_alias(aliases, spelling, short)
    return aliases


def audit_property_aliases(ucd, aliases):
    canonical_names = {}
    for short, long, *extra in records(ucd):
        for spelling in [short, long, *extra]:
            put_alias(canonical_names, spelling, long)
    for spelling, canonical in aliases.items():
        if canonical in ("ASCII", "Any", "Assigned"):
            continue
        if canonical_names.get(spelling) != canonical:
            raise ValueError(f"ECMAScript alias does not match the pinned UCD: {spelling}")


def unicode_data_checks(text):
    categories = defaultdict(list)
    mirrored = []
    pending = None
    for code, name, category, _, _, _, _, _, _, mirror, *_ in records(text):
        low, high = interval(code)
        if name.endswith(", First>"):
            if pending is not None:
                raise ValueError("nested UnicodeData First record")
            pending = (low, name.removesuffix(", First>"), category, mirror)
            continue
        if name.endswith(", Last>"):
            if pending is None or pending[1:] != (
                name.removesuffix(", Last>"),
                category,
                mirror,
            ):
                raise ValueError("unpaired UnicodeData Last record")
            low = pending[0]
            pending = None
        elif pending is not None:
            raise ValueError("UnicodeData First record without a Last record")
        categories[category].append((low, high))
        if mirror == "Y":
            mirrored.append((low, high))
    if pending is not None:
        raise ValueError("unterminated UnicodeData First record")
    categories["Cn"] = list(complement(normalize(
        item for ranges in categories.values() for item in ranges
    )))
    return {key: normalize(ranges) for key, ranges in categories.items()}, normalize(mirrored)


def category_sets(derived, unicode_data):
    atomic = {key: normalize(ranges) for key, ranges in grouped_ranges(records(derived)).items()}
    if atomic != unicode_data:
        raise ValueError("UnicodeData and DerivedGeneralCategory partitions disagree")
    aggregates = {
        prefix: normalize(
            bounds for key, ranges in atomic.items() if key.startswith(prefix) for bounds in ranges
        )
        for prefix in "CLMNPSZ"
    }
    aggregates["LC"] = normalize(atomic["Ll"] + atomic["Lt"] + atomic["Lu"])
    return atomic | aggregates


def binary_sets(inputs, accepted, category, mirrored):
    sets = {
        "ASCII": ((0, 0x7F),),
        "Any": ((0, LAST_CODE_POINT),),
        "Assigned": tuple(complement(category["Cn"])),
    }
    for source, count in BINARY_SOURCES.items():
        groups = grouped_ranges(records(inputs[source]))
        names = accepted.intersection(groups)
        if len(names) != count or sets.keys() & names:
            raise ValueError(f"unexpected binary property rows in {source}")
        sets.update((name, normalize(groups[name])) for name in names)
    if sets.keys() != accepted or sets["Bidi_Mirrored"] != mirrored:
        raise ValueError("inconsistent binary property memberships")
    return sets


def script_sets(script_text, extension_text, aliases):
    if "# @missing: 0000..10FFFF; Unknown" not in script_text:
        raise ValueError("Script default must be Unknown")
    if "# @missing: 0000..10FFFF; <script>" not in extension_text:
        raise ValueError("Script_Extensions default must be Script")
    explicit_scripts = grouped_ranges(
        (bounds, aliases[name]) for bounds, name in records(script_text)
    )
    scripts = {
        key: normalize(explicit_scripts[key])
        for key in set(aliases.values())
    }
    scripts["Zzzz"] = tuple(complement(normalize(
        bounds for ranges in scripts.values() for bounds in ranges
    )))

    overrides = []
    extensions = defaultdict(list)
    for bounds, names in records(extension_text):
        extent = interval(bounds)
        overrides.append(extent)
        for name in names.split():
            extensions[aliases[name]].append(extent)
    inherited = tuple(complement(normalize(overrides)))
    return scripts, {
        key: normalize(extensions[key] + list(intersection(ranges, inherited)))
        for key, ranges in scripts.items()
    }


def audit(aliases, sets):
    for family, mapping in aliases.items():
        spelling_stream = "".join(
            f"{spelling}\t{canonical}\n" for spelling, canonical in sorted(mapping.items())
        )
        verify(f"{family} alias stream", spelling_stream.encode("ascii"), ALIAS_DIGESTS[family])
    for family, members in sets.items():
        range_stream = []
        for key, ranges in sorted(members.items()):
            range_stream.append(f"{key}\t{len(ranges)}\n")
            range_stream.extend(f"{lo:06X}\t{hi:06X}\n" for lo, hi in ranges)
        verify(f"{family} range stream", "".join(range_stream).encode("ascii"), RANGE_DIGESTS[family])


def rust_aliases(name, aliases, rust_type, keys):
    yield f"pub(super) static {name}: &[(&str, {rust_type})] = &["
    for alias, canonical in sorted(aliases.items()):
        yield f'    ("{alias}", {keys[canonical]}),'
    yield "];"
    yield ""


def rust_source(aliases, sets):
    property_index = {}
    range_pool = []
    range_locations = {}
    set_locations = []
    start = {}
    for family, members in sets.items():
        start[family] = len(set_locations)
        for name, ranges in sorted(members.items()):
            property_index[family, name] = len(set_locations)
            if ranges not in range_locations:
                range_locations[ranges] = (len(range_pool), len(ranges))
                range_pool.extend(ranges)
            set_locations.append(range_locations[ranges])
    if len(range_pool) > 0xFFFF or len(set_locations) > 0xFFFF:
        raise ValueError("compiled property tables exceed the 16-bit storage layout")
    if max(len(alias) for mapping in aliases.values() for alias in mapping) != 28:
        raise ValueError("unexpected maximum property spelling length")
    if max(count for _, count in set_locations) != 894:
        raise ValueError("unexpected maximum property range count")

    yield "// Generated by targets/rust/generate-regexp-property-data.py from pinned sources."
    yield "// Unicode License V3 notice: src/syntax/UNICODE-LICENSE.txt at the PigIron root."
    yield ""
    yield "use super::{Family, Range};"
    yield ""
    yield f'pub(super) const SCRIPT_OFFSET: u16 = {start["script"]};'
    yield f'pub(super) const SCRIPT_EXTENSIONS_OFFSET: u16 = {start["extensions"]};'
    yield ""
    yield from rust_aliases("FAMILY", aliases["family"], "Family", {
        key: f"Family::{key.replace('_', '')}" for key in aliases["family"].values()
    })
    for family in ("binary", "category", "script"):
        keys = {}
        for key in aliases[family].values():
            index = property_index[family, key]
            keys[key] = index - start[family] if family == "script" else index
        yield from rust_aliases(family.upper(), aliases[family], "u16", keys)

    yield "pub(super) static SETS: &[(u16, u16)] = &["
    for offset, count in set_locations:
        yield f"    ({offset}, {count}),"
    yield "];"
    yield ""
    yield "pub(super) static RANGES: &[Range] = &["
    for first, last in range_pool:
        yield f"    Range::new(0x{first:06X}, 0x{last:06X}),"
    yield "];"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("ecma262", type=Path)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path(__file__).parents[2] / "gen/regexp-property-data/src/tables.rs",
    )
    args = parser.parse_args()
    archive = verify("UCD.zip", args.archive.read_bytes(), ARCHIVE_DIGEST)
    with ZipFile(BytesIO(archive)) as ucd:
        inputs = {
            name: verify(name, ucd.read(name), digest).decode("utf-8")
            for name, digest in UCD_DIGESTS.items()
        }
    ecma = [
        ecma_aliases(verify(name, (args.ecma262 / name).read_bytes(), digest))
        for name, digest in ECMA_DIGESTS.items()
    ]
    aliases = {
        "family": ecma[0],
        "binary": ecma[1],
        "category": value_aliases(inputs["PropertyValueAliases.txt"], "gc"),
        "script": value_aliases(inputs["PropertyValueAliases.txt"], "sc"),
    }
    audit_property_aliases(inputs["PropertyAliases.txt"], ecma[0] | ecma[1])
    category_oracle, mirroring_oracle = unicode_data_checks(inputs["UnicodeData.txt"])
    categories = category_sets(inputs["extracted/DerivedGeneralCategory.txt"], category_oracle)
    binary = binary_sets(inputs, set(ecma[1].values()), categories, mirroring_oracle)
    scripts, extensions = script_sets(
        inputs["Scripts.txt"], inputs["ScriptExtensions.txt"], aliases["script"]
    )
    sets = {"binary": binary, "category": categories, "script": scripts, "extensions": extensions}
    audit(aliases, sets)
    args.output.write_bytes(("\n".join(rust_source(aliases, sets)) + "\n").encode("ascii"))


if __name__ == "__main__":
    main()
