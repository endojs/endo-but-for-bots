#!/usr/bin/env python3
"""Cross-check the profile 61 Execution address census and retained checkpoint."""
import csv
import hashlib
import re
import sqlite3
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
IMAGE = ROOT / "tests/support/json61/profile61-consumer.sqlite"
REGISTRY = ROOT / "spec/registries/native-reclamation-execution-61.tsv"
WIDTHS = {"00": 1, "01": 1, "02": 1, "03": 1, "u32": 4, "u64": 8,
          "host": 8, "compartment": 8, "object": 8, "id": 8, "ordinal": 8, "digest": 32}
BOUNDS = {"reaction": (8, 1024), "scope": (4, 513), "value-slot": (4, 2050),
          "loop": (4, 256), "pattern": (4, 256),
          "literal-slot": (4, 256), "spread-slot": (4, 256),
          "entry": (4, 65536), "level": (4, 257)}
SLOTS = ("scope/", "value/", "pending/", "for-of/", "for-in/",
         "binding-iterator/", "binding-reference/", "spread/", "object-literal/")


def source(path):
    return (ROOT / "src" / path).read_text()


def named_function(path, name):
    code = source(path)
    start = re.search(rf"\bfn {name}\b", code).start()
    return code[start:code.index("\n}", start) + 2]


def word(data):
    return int.from_bytes(data, "big")


def prefix_bytes(prefix):
    if prefix.startswith("promise/+"):
        return b"promise/" + bytes.fromhex(prefix.removeprefix("promise/+"))
    return prefix.encode("ascii")


def load_registry():
    with REGISTRY.open(newline="") as stream:
        rows = list(csv.DictReader(stream, delimiter="\t"))
    by_prefix = defaultdict(list)
    for row in rows:
        by_prefix[prefix_bytes(row["prefix"])].append(row)
    assert len({row["role"] for row in rows}) == len(rows)
    assert {key for key, variants in by_prefix.items() if len(variants) > 1} == {
        b"script-bound-function/"
    }
    assert not any(key.startswith(other) for key in by_prefix
                   for other in by_prefix if key != other)
    return by_prefix


def production(path):
    test_module = r"(?m)^#\[cfg\(test\)\]\n(?:pub\(super\) )?mod tests\b"
    return re.split(test_module, path.read_text(), maxsplit=1)[0]


def check_source(families):
    continuation = "heap/continuation.rs"
    async_generators = "heap/async_generators.rs"
    promise_codec = "../gen/promise-codec/src/lib.rs"
    table = re.search(r"const GENERATOR_TABLES[^=]+=(.*?);", source(continuation), re.S)
    assert tuple(re.findall(r'b"([^"]+)"', table[1])) == SLOTS
    assert 'b"script-async-"' in source(continuation)
    assert 'b"script-generator-"' in named_function(continuation, "generator_key")
    assert 'b"script-async-generator"' in named_function(async_generators, "key")
    assert "super::async_generators::key(" in named_function(continuation, "generator_point")
    assert "slot_point(" in named_function(continuation, "suspension_slot")
    assert 'b"promise/"' in named_function(promise_codec, "key")
    for variants in families.values():
        for row in variants:
            prefix, role = row["prefix"], row["role"]
            path, locator = row["source"].split(":")
            code = source(path)
            if path == promise_codec:
                selector = int(prefix[-2:], 16)
                assert f"key({selector}," in named_function(path, locator)
            elif path == continuation:
                suffix = next((slot for slot in SLOTS if prefix.endswith("-" + slot)), None)
                if suffix is not None:
                    assert f'{locator}: &[u8] = b"{suffix}"' in code, row
                elif role in ("GeneratorFrame", "GeneratorDelegate"):
                    suffix = "frame/" if role == "GeneratorFrame" else "delegate/"
                    assert f'b"{suffix}"' in code, row
                else:
                    assert f'{locator}: &[u8] = b"{prefix}"' in code, row
            elif "/async_generators" in path:
                suffix = prefix.removeprefix("script-async-generator")
                assert f'b"{suffix}"' in code, row
            elif path == "heap/bound_function.rs":
                selector = int(row["key_tail"].split("+")[1], 16)
                assert f'KEY_PREFIX: &[u8] = b"{prefix}"' in code, row
                assert f"{locator}: u8 = {selector};" in code, row
            elif re.search(rf"\bconst {locator}\b", code):
                assert f'{locator}: &[u8] = b"{prefix}"' in code, row
            else:
                assert f'b"{prefix}"' in named_function(path, locator), row

    # Guard the independently enumerated production address-construction sites.
    # Exclude read-only compatibility views and the test-only direct points.
    expected = {
        "heap/arrow_new_target.rs", "heap/async_from_sync.rs", "heap/async_generators.rs",
        "heap/bigint_wrapper.rs", "heap/bound_function.rs", "heap/classes.rs",
        "heap/continuation.rs", "heap/derived.rs", "heap/for_in.rs",
        "heap/method_home.rs", "heap/private_classes.rs", "heap/promise.rs",
        "heap/promise_aggregate.rs", "heap/promise_combinators.rs", "heap/promise_finally.rs",
        "heap/spread.rs", "heap/symbol.rs", "heap/template_literals.rs",
        "program_wire.rs", "vm.rs", "vm/closures.rs",
    }
    read_only = {
        "heap/async_generators/drain_transfer.rs", "heap/class_transfer.rs",
        "heap/expression_transfer.rs", "heap/generator_transfer.rs",
    }
    found = set()
    for path in (ROOT / "src").rglob("*.rs"):
        relative = path.relative_to(ROOT / "src").as_posix()
        if path.name == "tests.rs" or (not relative.startswith(("heap/", "vm/"))
                                       and relative not in expected):
            continue
        code = production(path)
        if re.search(r"space: Space::Execution\b|frame_point\(Space::Execution", code):
            found.add(relative)
    assert found - read_only == expected, (found - read_only - expected, expected - found)

    non_execution = {
        "script-global/", "script-global-identity/", "script-async/",
        "script-for-in", "script-promise", "script-spread", "script-symbol",
    }
    dynamic_prefixes = {"script-async-generator", "script-async-", "script-generator-"}
    for relative in expected:
        literals = re.findall(r'b"((?:script-|admit)[-a-z:/]*)"', production(ROOT / "src" / relative))
        for prefix in literals:
            assert prefix.encode() in families or prefix in non_execution | dynamic_prefixes, (
                relative, prefix
            )
    tables = "\n".join(production(ROOT / "src/heap" / path) for path in (
        "async_generators.rs", "async_generators/transfer.rs"
    ))
    for table in set(re.findall(r'key\(b"([-/a-z]+)"', tables)):
        assert prefix_bytes("script-async-generator" + table) in families, table


def check_transfer_dispatch():
    path = "store/transfer.rs"
    artifacts = named_function(path, "check_artifacts")
    assert 'strip_prefix(b"admit:")' in artifacts
    assert 'strip_prefix(b"admit-guest:")' in artifacts
    assert "artifact.get(24..56)" in artifacts
    checks = named_function(path, "validate_profile_points")
    dispatch = set(re.findall(r"crate::heap::([a-z_]+)::validate_(?:transfer|transfer_point|points)\(", checks))
    assert dispatch == {
        "arguments", "async_from_sync", "async_generators", "bigint_wrapper", "bound_function",
        "class_transfer", "for_in", "generator_transfer", "promise_combinators", "promise_finally",
        "regexp", "symbol", "template_literals",
    }
    assert "check_artifacts(points, profile)?.validate(" in checks


def check_source_bounds():
    def bound(path, name):
        expression = re.search(rf"\bconst {name}: [a-z0-9]+ = ([0-9_ +]+);", source(path))
        return sum(int(term) for term in expression[1].split("+"))

    assert BOUNDS["reaction"][1] == bound("heap/promise.rs", "MAX_PROMISE_REACTIONS")
    continuation = "heap/continuation.rs"
    assert BOUNDS["scope"][1] == bound(continuation, "MAX_SCOPES")
    assert BOUNDS["value-slot"][1] == (
        2 + bound(continuation, "MAX_OPERANDS") + bound(continuation, "MAX_COMPLETIONS")
    )
    for field in ("loop", "pattern", "literal-slot", "spread-slot"):
        assert BOUNDS[field][1] == bound(continuation, "MAX_PENDING")
    assert BOUNDS["level"][1] == 1 + bound("heap/for_in.rs", "MAX_LEVELS")
    for path, cap in (
        ("heap/for_in.rs", "MAX_KEYS"),
        ("heap/promise_aggregate.rs", "MAX_AGGREGATE_ELEMENTS"),
        ("heap/bound_function.rs", "MAX_BOUND_ARGUMENTS"),
    ):
        assert BOUNDS["entry"][1] == bound(path, cap)


def utf16(data):
    return len(data) % 2 == 0 and len(data) <= 2 * 65536


def tail_matches(grammar, data):
    if grammar == "-":
        return not data
    for field in grammar.split("+"):
        if field == "name":
            try:
                data.decode("utf-8")
            except UnicodeDecodeError:
                return False
            return True
        if field == "utf16":
            return utf16(data)
        if field == "encoded-name":
            return data.startswith(b"\x05") and utf16(data[1:])
        if field == "builder":
            return (len(data) == 13 and data[0] in (0, 1, 2)
                    and word(data[1:9]) != 0 and word(data[9:]) < 256)
        if field == "private":
            width = word(data[:2])
            return (0 < width <= 130 and len(data) == 2 + width + 12
                    and data[2] in (6, 7) and word(data[-12:-4]) != 0)
        width, limit = BOUNDS[field] if field in BOUNDS else (WIDTHS[field], None)
        field_data, data = data[:width], data[width:]
        if len(field_data) != width:
            return False
        if field in ("object", "id", "level", "ordinal") and not word(field_data):
            return False
        if field in ("00", "01", "02", "03") and field_data != bytes.fromhex(field):
            return False
        if limit is not None and word(field_data) >= limit:
            return False
    return not data


def classify(families, key):
    for prefix, rows in families.items():
        if key.startswith(prefix):
            matches = [row for row in rows if tail_matches(row["key_tail"], key[len(prefix):])]
            assert len(matches) <= 1, key.hex()
            return matches[0]["role"] if matches else "malformed"
    return "malformed" if key.startswith(b"promise/") else "unsupported"


def check_boundaries(families):
    for prefix, variants in families.items():
        for row in variants:
            example = {
                "name": b"binding", "utf16": b"", "encoded-name": b"\x05",
                "builder": b"\x00" + (1).to_bytes(8) + bytes(4),
                "private": b"\x00\x09\x06" + (1).to_bytes(8) * 2 + bytes(4),
                "-": b"",
            }
            sample = b""
            for field in row["key_tail"].split("+"):
                if field in example:
                    sample += example[field]
                elif field in ("00", "01", "02", "03"):
                    sample += bytes.fromhex(field)
                elif field in BOUNDS:
                    sample += (BOUNDS[field][1] - 1).to_bytes(BOUNDS[field][0])
                else:
                    sample += (1).to_bytes(WIDTHS[field])
            assert classify(families, prefix + sample) == row["role"], row
            assert classify(families, prefix + sample + b"\xff") == "malformed", row
            if row["key_tail"].split("+")[-1] not in {"-", "encoded-name", "name", "utf16"}:
                assert classify(families, prefix + sample[:-1]) == "malformed", row
    assert classify(families, b"promise/\xff") == "malformed"
    assert classify(families, b"script-unassigned/") == "unsupported"
    assert classify(families, b"script-closure/" + bytes(8)) == "malformed"
    assert classify(families, b"script-for-in-snapshot/" + (1).to_bytes(8) + bytes(8)) == "malformed"
    sparse_entry = (1).to_bytes(8) + (65536).to_bytes(4)
    assert classify(families, b"script-spread-entry/" + sparse_entry) == "SpreadEntry"
    assert classify(families, b"promise/\x03" + (1).to_bytes(8) + (1024).to_bytes(8)) == "malformed"


def check_fixture(families):
    with sqlite3.connect(f"{IMAGE.as_uri()}?mode=ro&immutable=1", uri=True) as db:
        assert db.execute("PRAGMA user_version").fetchone() == (3,)
        assert db.execute("SELECT version FROM pigiron_meta").fetchone() == ("61+consumer-invoke-1",)
        points = {(space, key): body for space, key, body in
                  db.execute("SELECT space, key, value FROM pigiron_record")}
    found = defaultdict(dict)
    for (space, key), body in points.items():
        if space == 3:
            role = classify(families, key)
            assert role not in {"unsupported", "malformed"}, (key.hex(), role)
            found[role][key] = body
    assert set(found) == {
        "ArrowThis", "AwaitFrame", "AwaitScope", "AwaitValue", "Capability", "Closure",
        "EndowmentHome", "GlobalFunctionName", "GlobalLexical", "HostAdmission",
        "JobQueue", "PromiseState", "Reaction", "Resolver", "ResolverGate", "ScopedCell",
    }
    for key, digest in found["HostAdmission"].items():
        artifact = points[2, digest]
        assert len(digest) == 32 and hashlib.sha256(artifact).digest() == digest
        assert artifact[8:20] == bytes.fromhex("02003d000100000000000000")
        assert artifact[24:56] == key[-32:]
    for key, header in found["AwaitFrame"].items():
        identity = key[-8:]
        assert points[0, b"script-async/" + identity] == b"\x01"
        assert len(header) == 109 and header[64:72] != bytes(8)
        assert points[3, b"script-promise-capability/" + header[64:72]]
        awaited = header[72:80]
        assert header[80] == 0  # PendingReaction
        state = points[3, b"promise/\x01" + awaited]
        assert len(state) == 9 and state[0] == 0 and word(state[1:]) > word(header[81:89])
        reaction = points[3, b"promise/\x03" + awaited + header[81:89]]
        assert len(reaction) == 34 and reaction[8] == reaction[25] == 1
        assert reaction[9:17] == reaction[26:] == identity
        assert reaction[:8] == reaction[17:25] == header[48:56]
        assert points[2, header[:32]]
        for role, prefix, count in (
            ("AwaitScope", b"script-async-scope/", word(header[89:93])),
            ("AwaitValue", b"script-async-value/", 2 + word(header[93:97]) + word(header[97:101])),
        ):
            member_prefix = prefix + identity
            actual = {key for key in found[role] if key.startswith(member_prefix)}
            assert actual == {member_prefix + slot.to_bytes(4) for slot in range(count)}
    queue = found["JobQueue"][b"promise/\x05"]
    assert len(queue) == 16 and queue[8:] == bytes(8)
    print(f"retained profile 61 fixture: {sum(map(len, found.values()))} points and {len(found)} roles")


def main():
    families = load_registry()
    check_source(families)
    check_source_bounds()
    check_transfer_dispatch()
    check_boundaries(families)
    check_fixture(families)
    print(f"Execution census: {sum(map(len, families.values()))} typed key patterns")


if __name__ == "__main__":
    main()
