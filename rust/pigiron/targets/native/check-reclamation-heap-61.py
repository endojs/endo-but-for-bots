#!/usr/bin/env python3
"""Check key-family disjointness, source tags, and a retained profile-61 image."""

import csv
import re
import sqlite3
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "src"
TABLE = ROOT / "spec/registries/native-reclamation-heap-61.tsv"
IMAGE = ROOT / "tests/support/json61/profile61-consumer.sqlite"


def source(path):
    return (SRC / path).read_text(encoding="utf-8")


def prefix_bytes(text):
    return text[6:].encode("ascii") if text.startswith("ascii:") else bytes.fromhex(text)


def constant(path, name):
    match = re.search(rf"\bconst {name}: [^=\n]+ = ([^;\n]+);", source(path))
    assert match, (path, name)
    return match[1]


def byte_constant(path, name):
    return int(constant(path, name), 0)


def rust_function(path, name):
    text = source(path)
    match = re.search(rf"(?m)^( *)[^\n]*\bfn {name}\(", text)
    assert match, (path, name)
    end = text.index("\n" + match[1] + "}", match.end())
    return text[match.start() : end]


def object_decoder_tags():
    decoded = rust_function("heap.rs", "decode")
    patterns = set(re.findall(r"(?m)^ +\[([^]\n]+)\](?: if | =>)", decoded))
    tokens = {
        atom.strip()
        for pattern in patterns
        for atom in pattern.split(",")[0].split("|")
    }
    tags = set()
    for token in tokens:
        if token[0].isdigit():
            tags.add(int(token, 0))
        elif "::" in token:
            module, name = token.split("::")
            tags.add(byte_constant(f"heap/{module}.rs", name))
        else:
            tags.add(byte_constant("heap.rs", token))
    # The private handlers write their header directly and have separate readers.
    for path, function, tag in (
        ("heap/async_from_sync.rs", "allocate_sync_handler", "OBJECT_TAG"),
        ("heap.rs", "allocate_async_generator_handler", "async_generators::HANDLER_TAG"),
    ):
        writer = rust_function(path, function)
        assert f"vec![{tag}]" in writer, (path, tag)
        if "::" in tag:
            module, tag = tag.split("::")
            path = f"heap/{module}.rs"
        tags.add(byte_constant(path, tag))
    return tags


def check_source_addresses(families):
    # Scan direct Heap/Allocation point constructors independently of the registry.
    # Read probes, physical reconstruction and inline fixtures are included so an
    # additional constructor is reviewed even if the address turns out to be reused.
    expected_direct = {
        "heap/arguments.rs": {"Heap"},
        "heap/async_from_sync/transfer.rs": {"Allocation"},
        "heap/async_from_sync.rs": {"Allocation"},
        "heap/async_generators/drain_transfer.rs": {"Allocation"},
        "heap/bigint_wrapper.rs": {"Allocation"},
        "heap/class_transfer.rs": {"Allocation"},
        "heap/derived.rs": {"Allocation"},
        "heap/for_in.rs": {"Allocation"},
        "heap/generator_transfer.rs": {"Allocation"},
        "heap/inventory.rs": {"Allocation"},
        "heap/projection/targets.rs": {"Allocation"},
        "heap/promise.rs": {"Allocation"},
        "heap/regexp.rs": {"Heap", "Allocation"},
        "heap/spread.rs": {"Allocation"},
        "heap/string_iterator.rs": {"Heap"},
        "heap/symbol.rs": {"Allocation"},
        "heap/template_literals.rs": {"Allocation"},
        "heap.rs": {"Heap", "Allocation"},
        "sqlite/mask_pack.rs": {"Heap"},
        "store.rs": {"Heap"},
        "vm/bigint_wrappers.rs": {"Allocation"},
        "vm/compartment.rs": {"Allocation"},
        "vm/realm/native_errors.rs": {"Heap", "Allocation"},
    }
    constructors = re.compile(r"space:\s*(?:crate::store::)?Space::(Heap|Allocation)\s*,")
    direct = {}
    binary_prefixes = {prefix[0] for space, prefix in families if space == "Heap" and len(prefix) == 1}
    for path in sorted(SRC.rglob("*.rs")):
        path = path.relative_to(SRC)
        if "tests" in path.parts or path.stem == "tests" or path.stem.endswith("_tests"):
            continue
        text = source(path)
        spaces = set(constructors.findall(text))
        if spaces:
            direct[str(path)] = spaces
        for tag in re.findall(r"\bobject_key\([^,]+,\s*(0x[0-9a-f]+|[0-9]+)\s*\)", text):
            assert int(tag, 0) in binary_prefixes, (path, tag)
    assert direct == expected_direct, (
        {path: spaces for path, spaces in direct.items() if expected_direct.get(path) != spaces},
        expected_direct.keys() - direct.keys(),
    )


def check_transfer_dispatch():
    expected = {
        "bigint_wrapper", "regexp", "arguments", "promise_finally", "promise_combinators",
        "async_from_sync", "async_generators", "generator_transfer", "class_transfer",
        "template_literals", "for_in", "symbol", "bound_function",
    }
    assembled = rust_function("store/transfer.rs", "validate_profile_points")
    assert set(re.findall(r"crate::heap::(\w+)::validate_\w+\(", assembled)) == expected
    assert "crate::heap::validate_set_transfer(" in assembled
    assert "check_artifacts(points, profile)?.validate(" in assembled
    per_point = rust_function("store/transfer.rs", "validate_transfer_point")
    assert set(re.findall(r"\b(validate_\w+)\(key, record, profile\)", per_point)) == {
        "validate_native_error_transfer_point", "validate_string_iterator_transfer_point",
        "validate_boxed_scalar_transfer_point",
    }
    assert "CONSTRUCTIBLE_CLOSURE_TAG" in per_point


def load_registry():
    with TABLE.open(encoding="utf-8", newline="") as table:
        rows = list(csv.DictReader(table, delimiter="\t"))
    families = defaultdict(dict)
    roles = set()
    for row in rows:
        space, prefix, tail, variant, role, codec = row.values()
        prefix = prefix_bytes(prefix)
        assert prefix
        assert role not in roles, role
        roles.add(role)
        group = families[space, prefix]
        assert variant not in group, row
        group[variant] = tail, role
        path, symbol = codec.split(":")
        text = source(path)
        assert re.search(rf"\b{symbol}\b", text), codec
        if (space, prefix) == ("Heap", b"\x01"):
            continue
        if re.search(rf"\bconst {symbol}:", text):
            literal = constant(path, symbol)
            if literal.startswith('b"'):
                assert prefix == literal[2:-1].encode("ascii"), row
            else:
                assert prefix == bytes([int(literal, 0)]), row
        elif role == "StringProperty":
            # The codec locator names the builder, which delegates to the constant.
            assert "property::STRING_PROPERTY_PREFIX" in rust_function(path, symbol)
            assert prefix == bytes([byte_constant("heap/property.rs", "STRING_PROPERTY_PREFIX")])
        elif role == "SpeciesProperty":
            assert re.search(rf"object_key\(id, {prefix[0]}\)", rust_function(path, symbol))
        else:
            assert role == "CompartmentFrontier", row
            assert f'b"{prefix.decode()}"' in rust_function(path, symbol)

    entries = sorted(families)
    for (space, prefix), (next_space, next_prefix) in zip(entries, entries[1:]):
        assert space != next_space or not next_prefix.startswith(prefix), (space, prefix, next_prefix)
    for family, variants in families.items():
        if family == ("Heap", b"\x01"):
            assert all(tail == "object" for tail, _ in variants.values())
        else:
            assert len(variants) == 1, family
    assert {int(tag, 16) for tag in families["Heap", b"\x01"]} == object_decoder_tags()
    return families


def fixed_tail(tail, width):
    return int.from_bytes(tail, "big") != 0 and len(tail) == width


def key_tail_matches(grammar, suffix):
    """Check framing only. Manifest, Value and owner validation are separate."""
    if grammar == "-":
        return not suffix
    parts = grammar.split("+")
    for part in parts:
        if part in {"object", "symbol", "u64", "u32", "radix-node"}:
            size = {"object": 8, "symbol": 8, "u64": 8, "u32": 4, "radix-node": 9}[part]
            field, suffix = suffix[:size], suffix[size:]
            if len(field) != size:
                return False
            if part in {"object", "symbol"} and not fixed_tail(field, 8):
                return False
            if part == "radix-node":
                depth, number = field[0], int.from_bytes(field[1:], "big")
                if depth > 15 or number >= 16**depth:
                    return False
            continue
        assert part == parts[-1], grammar
        if part == "utf16":
            return len(suffix) <= 2 * 65_536 and len(suffix) % 2 == 0
        if part == "manifest-symbol":
            try:
                suffix.decode("utf-8")
            except UnicodeDecodeError:
                return False
            return 0 < len(suffix) <= 128 and suffix != b"species"
        if part == "canonical-value":
            return bool(suffix) and suffix[0] in (*range(8), 11, 12, 13)
        if part == "own-key":
            subkey = {
                0x02: "utf16",
                0x06: "-",
                0x08: "manifest-symbol",
                0x17: "symbol",
            }.get(suffix[0] if suffix else None)
            return subkey is not None and key_tail_matches(subkey, suffix[1:])
        raise AssertionError(grammar)
    return not suffix


def classify(families, space, key, body):
    for (candidate, prefix), variants in families.items():
        if candidate != space or not key.startswith(prefix):
            continue
        if (space, prefix) == ("Heap", b"\x01"):
            selected = variants.get(body[:1].hex())
            if selected is None:
                return "malformed"
        else:
            selected = next(iter(variants.values()))
        grammar, role = selected
        if not key_tail_matches(grammar, key[len(prefix) :]):
            return "malformed"
        if space == "Allocation" and not fixed_tail(body, 8):
            return "malformed"
        return role
    return "unsupported"


def check_fixture(families):
    with sqlite3.connect(f"{IMAGE.as_uri()}?mode=ro&immutable=1", uri=True) as db:
        assert db.execute("PRAGMA user_version").fetchone() == (3,)
        assert db.execute("SELECT version FROM pigiron_meta").fetchone() == ("61+consumer-invoke-1",)
        assert not db.execute("SELECT 1 FROM pigiron_set_mask_pack LIMIT 1").fetchall()
        pairs = db.execute(
            "SELECT space, key, value FROM pigiron_record WHERE space IN (1, 4) "
            "UNION ALL SELECT space, key, value FROM pigiron_collection"
        ).fetchall()
    seen = set()
    for space, key, value in pairs:
        logical = {1: "Heap", 4: "Allocation"}[space]
        role = classify(families, logical, key, value)
        assert role not in {"malformed", "unsupported"}, (logical, key.hex(), role)
        seen.add(role)
    assert {"Ordinary", "StringProperty", "OwnKeyPosition", "OwnKeySlot",
            "ObjectFrontier", "PromiseIdentityFrontier"} <= seen
    print(f"retained profile 61 fixture: {len(pairs)} points and {len(seen)} roles")


def check_boundaries(families):
    owner = bytes(7) + b"\x01"
    cases = (
        ("Heap", b"\x01" + owner, b"\x1e", "AsyncFromSyncHandler"),
        ("Heap", b"\x01" + owner, b"\x20", "AsyncGeneratorDrainHandler"),
        ("Heap", b"\x01" + owner, b"\x23", "malformed"),
        ("Heap", b"\x01" + owner, b"", "malformed"),
        ("Heap", b"\x01" + bytes(8), b"\x01", "malformed"),
        ("Heap", b"\x02" + owner, b"\x00", "StringProperty"),
        ("Heap", b"\x02" + owner + b"a", b"\x00", "malformed"),
        ("Heap", b"\x08" + owner + b"species", b"\x00", "malformed"),
        ("Heap", b"\x0c" + owner + b"\x06", bytes(8), "OwnKeyPosition"),
        ("Heap", b"\x1a" + owner + bytes(8) + bytes(9), bytes(2), "SetMask"),
        ("Heap", b"\x1a" + owner + bytes(8) + b"\x10" + bytes(8), bytes(2), "malformed"),
        ("Heap", b"script-regexp-source/" + owner, b"", "RegExpSource"),
        ("Heap", b"script-regexp-source/" + owner + b"\x00", b"", "malformed"),
        ("Heap", b"script-promise", owner, "unsupported"),
        ("Heap", b"", b"", "unsupported"),
        ("Allocation", b"script-promise", owner, "PromiseIdentityFrontier"),
        ("Allocation", b"script-promise", b"", "malformed"),
        ("Allocation", b"script-promise/", owner, "malformed"),
    )
    for space, key, record, expected in cases:
        assert classify(families, space, key, record) == expected, (space, key)


def main():
    families = load_registry()
    check_source_addresses(families)
    check_transfer_dispatch()
    check_boundaries(families)
    check_fixture(families)
    print(f"{len(families)} disjoint key families checked")


if __name__ == "__main__":
    main()
