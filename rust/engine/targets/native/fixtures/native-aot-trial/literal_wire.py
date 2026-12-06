"""Encode the independent hand-authored IH-AOT-TRIAL-1 literal wire fixture."""

import hashlib
import json
import struct


def encode_literal():
    source = "1;".encode("utf-16-le")
    context = b"IH-AOT-TRIAL-SOURCE\0" + struct.pack("<HHHI", 1, 1, 2, 2)
    source_digest = hashlib.sha256(context + source).digest()
    code = bytes.fromhex("0c 00 72 01 bb a9")
    symbols = struct.pack("<H", 1)
    counts = struct.pack("<4H", 1, 0, 0, 0)
    entry = struct.pack("<II6H", 0, len(code), 65535, 0, 0, 1, 0, 0)
    metadata = counts + entry
    header = struct.pack(
        "<8s4H4I32s",
        b"IHAOT001",
        1,
        1,
        1,
        0,
        0,
        len(code),
        len(symbols),
        len(metadata),
        source_digest,
    )
    return header + code + symbols + metadata


if __name__ == "__main__":
    wire = encode_literal()
    print(
        json.dumps(
            {
                "artifact_sha256": hashlib.sha256(wire).hexdigest(),
                "literal_wire_hex": wire.hex(),
                "literal_result": 1,
                "trailing_byte_wire_hex": (wire + b"\0").hex(),
                "trailing_byte_result": "malformed",
            },
            indent=2,
        )
    )
