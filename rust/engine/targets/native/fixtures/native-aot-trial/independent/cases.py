#!/usr/bin/env python3
"""Construct and freeze the admission inputs without a candidate implementation."""

import hashlib
import json
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parent
FIXTURE = json.loads((ROOT / "literal-wire.json").read_text(encoding="utf-8"))
DIGEST = FIXTURE["artifact_sha256"]
WIRE = bytes.fromhex(FIXTURE["literal_wire_hex"])
HEADER = struct.Struct("<8sHHHHIIII32s")
ENTRY = struct.Struct("<II6H")
CODE = WIRE[64:70]
SYMBOLS = b"\x01\x00"
META = WIRE[72:]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def source_digest(source, context):
    units = source.encode("utf-16-le", errors="surrogatepass")
    prefix = b"IH-AOT-TRIAL-SOURCE\0" + struct.pack("<HHHI", 1, 1, context, len(units) // 2)
    return hashlib.sha256(prefix + units).digest()


def envelope(code=CODE, symbols=SYMBOLS, metadata=META, source="1;", context=2):
    return HEADER.pack(
        b"IHAOT001", 1, 1, 1, 0, 0, len(code), len(symbols), len(metadata),
        source_digest(source, context),
    ) + code + symbols + metadata


def replace(wire, offset, fmt, value):
    patch = struct.pack("<" + fmt, value)
    assert 0 <= offset <= len(wire) - len(patch)
    return wire[:offset] + patch + wire[offset + len(patch):]


def table(counts=(1, 0, 0, 0), record=(0, 6, 65535, 0, 0, 1, 0, 0), tail=b""):
    return struct.pack("<4H", *counts) + ENTRY.pack(*record) + tail


def binding(wire, source="1;", context=2, entry=0, target=1):
    return {
        "source": source, "context": context, "entry": entry,
        "target": target, "artifact_sha256": sha(wire),
    }


def materialize(destination):
    assert CODE == bytes.fromhex("0c007201bba9")
    assert sha(WIRE) == DIGEST
    assert WIRE == envelope()
    assert WIRE == envelope(metadata=table())
    assert bytes.fromhex(FIXTURE["trailing_byte_wire_hex"]) == WIRE + b"\0"
    destination.mkdir(parents=True, exist_ok=True)
    cases = []

    def add(name, wire, verdict, *, result=None, canonical=None, authority=None):
        path = destination / (name + ".aot")
        path.write_bytes(wire)
        case = {
            "id": name, "artifact": path.name, "artifact_sha256": sha(wire),
            "verdict": verdict, "executed": verdict == "ok",
        }
        if result is not None:
            case["result"] = result
        if canonical:
            case["canonical_sha256"] = sha(wire)
        if authority is not None:
            case["authority"] = authority
        cases.append(case)

    add("literal", WIRE, "ok", result=FIXTURE["literal_result"], canonical=True)
    for value, name in [(0, "zero"), (127, "max"), (-128, "min"), (-1, "minus-one")]:
        code = replace(CODE, 3, "b", value)
        wire = envelope(code=code, source=f"{value};")
        add(f"literal-signed-{name}", wire, "ok", result=value, canonical=True)

    malformed = {
        "empty": b"",
        "truncated-header": WIRE[:63],
        "truncated-body": WIRE[:-1],
        "trailing-byte": bytes.fromhex(FIXTURE["trailing_byte_wire_hex"]),
        "reserved-bit": replace(WIRE, 14, "H", 1),
        "code-length-short": replace(WIRE, 20, "I", 5),
        "symbol-length-short": replace(WIRE, 24, "I", 1),
        "metadata-length-short": replace(WIRE, 28, "I", 27),
        "empty-code": envelope(code=b""),
        "empty-symbol-section": envelope(symbols=b""),
        "short-symbol-count": envelope(symbols=b"\x01"),
        "zero-symbol-count": envelope(symbols=b"\x00\x00"),
        "symbol-extra": envelope(symbols=b"\x01\x00a\x00"),
        "symbol-count-underfill": envelope(symbols=b"\x03\x00a\x00"),
        "symbol-unterminated": envelope(symbols=b"\x02\x00a"),
        "symbol-duplicate": envelope(symbols=b"\x03\x00a\x00a\x00"),
        "symbol-overlong": envelope(symbols=b"\x02\x00\xc1\x81\x00"),
        "symbol-invalid-continuation": envelope(symbols=b"\x02\x00\xc2a\x00"),
        "symbol-utf8-astral": envelope(symbols=b"\x02\x00\xf0\x9f\x98\x80\x00"),
        "metadata-short-counts": envelope(metadata=META[:7]),
        "metadata-no-entry": envelope(metadata=b"\0" * 8),
        "metadata-extra": envelope(metadata=META + b"\0"),
        "metadata-truncated-row": envelope(metadata=META[:-1]),
        "entry-start-inside-instruction": replace(WIRE, 80, "I", 1),
        "entry-end-inside-instruction": replace(WIRE, 84, "I", 2),
        "entry-end-out-of-section": replace(WIRE, 84, "I", 7),
        "entry-parent-self": replace(WIRE, 88, "H", 0),
        "entry-local-mismatch": replace(WIRE, 90, "H", 1),
        "entry-capture-mismatch": replace(WIRE, 92, "H", 1),
        "entry-operand-understated": replace(WIRE, 94, "H", 0),
        "entry-operand-overstated": replace(WIRE, 94, "H", 2),
        "entry-capture-first-mismatch": replace(WIRE, 96, "H", 1),
        "entry-handler-first-mismatch": replace(WIRE, 98, "H", 1),
        "capture-undeclared": envelope(metadata=table((1, 1, 0, 0), tail=b"\0" * 8)),
        "handler-unwitnessed": envelope(metadata=table(
            (1, 0, 1, 0), tail=struct.pack("<HHIIIHH", 0, 0, 0, 3, 3, 0, 0)
        )),
        "suspend-unwitnessed": envelope(metadata=table(
            (1, 0, 0, 1), tail=struct.pack("<HBBII4H", 0, 1, 1, 2, 4, 0, 0, 0, 0)
        )),
        "unknown-opcode": replace(WIRE, 66, "B", 255),
        "opcode-after-return": envelope(code=CODE + b"\xff", metadata=table(
            record=(0, 7, 65535, 0, 0, 1, 0, 0)
        )),
        "begin-nonzero-parameter": replace(WIRE, 65, "B", 1),
        "truncated-instruction": envelope(code=CODE[:3], metadata=table(
            record=(0, 3, 65535, 0, 0, 1, 0, 0)
        )),
        "no-return": envelope(code=CODE[:-1], metadata=table(
            record=(0, 5, 65535, 0, 0, 1, 0, 0)
        )),
        "set-result-without-operand": envelope(code=CODE[:2] + CODE[4:], metadata=table(
            record=(0, 4, 65535, 0, 0, 1, 0, 0)
        )),
    }
    for name, wire in malformed.items():
        add(name, wire, "malformed")
    for name, offset, fmt, value in [
        ("magic", 0, "8s", b"IHAOT999"),
        ("version", 8, "H", 2),
        ("profile", 10, "H", 2),
        ("goal", 12, "H", 2),
        ("features", 16, "I", 1),
    ]:
        add(f"unsupported-{name}", replace(WIRE, offset, fmt, value), "incompatible")

    limits = {
        "envelope-total": WIRE + bytes(262_145 - len(WIRE)),
        "code-bytes": envelope(code=CODE + bytes(131_073 - len(CODE))),
        "symbol-bytes": envelope(symbols=b"\x02\x00" + b"a" * 32_766 + b"\0"),
        "symbol-count": envelope(symbols=struct.pack("<H", 1026) + b"".join(
            f"s{i}\0".encode("ascii") for i in range(1025)
        )),
        "entry-count": envelope(metadata=table((1025, 0, 0, 0), tail=bytes(20 * 1024))),
        "capture-count": envelope(metadata=table((1, 2049, 0, 0), tail=bytes(8 * 2049))),
        "handler-count": envelope(metadata=table((1, 0, 2049, 0), tail=bytes(20 * 2049))),
        "suspend-count": envelope(metadata=table((1, 0, 0, 2049), tail=bytes(20 * 2049))),
        "entry-locals": replace(WIRE, 90, "H", 257),
        "entry-captures": replace(WIRE, 92, "H", 257),
        "entry-operands": replace(WIRE, 94, "H", 257),
    }
    for name, wire in limits.items():
        add(f"limit-{name}", wire, "limit")

    mapped = envelope(context=1)
    exact = binding(mapped, context=1)
    authorized = {"binding": exact, "grant_targets": [1], "request": exact}
    add("mapping-exact", mapped, "ok", result=1, authority=authorized)
    for label, updates, verdict in [
        ("different-unit", {"source": "2;"}, "authority"),
        ("trailing-lf", {"source": "1;\n"}, "authority"),
        ("line-ending", {"source": "1;\r\n"}, "authority"),
        ("embedded-nul", {"source": "1;\0"}, "authority"),
        ("unpaired-surrogate", {"source": "1;\ud800"}, "authority"),
        ("wrong-context", {"context": 2}, "authority"),
        ("missing-entry", {"entry": 1}, "authority"),
        ("wrong-target", {"target": 2}, "authority"),
        ("source-cap-control", {"source": "x" * 4096}, "authority"),
        ("source-limit", {"source": "x" * 4097}, "limit"),
        ("source-utf16-cap-control", {"source": "😀" * 2048}, "authority"),
        ("source-utf16-limit", {"source": "😀" * 2048 + "x"}, "limit"),
    ]:
        request = {**exact, **updates}
        add(f"mapping-{label}", mapped, verdict, authority={**authorized, "request": request})
    add("mapping-no-grant", mapped, "authority", authority={**authorized, "grant_targets": []})
    add("mapping-no-binding", mapped, "authority", authority={**authorized, "binding": None})
    add("mapping-second-grant", mapped, "ok", result=1, authority={
        **authorized, "grant_targets": [1, 2], "request": {**exact, "target": 2}
    })
    substituted = replace(mapped, 67, "b", 2)
    add("mapping-substituted-artifact", substituted, "authority", authority=authorized)
    mismatched = replace(mapped, 32, "B", mapped[32] ^ 1)
    wrong_digest_binding = binding(mismatched, context=1)
    add("mapping-source-header-mismatch", mismatched, "authority", authority={
        **authorized, "binding": wrong_digest_binding, "request": wrong_digest_binding,
    })
    (destination / "manifest.json").write_text(
        json.dumps(cases, indent=2, ensure_ascii=True) + "\n", encoding="ascii"
    )


if __name__ == "__main__":
    materialize(ROOT / "vectors")
