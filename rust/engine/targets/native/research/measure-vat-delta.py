#!/usr/bin/env python3
"""Measure closed SQLite files offline without retaining patches or identifiers."""

import argparse
from hashlib import sha256
import lzma
import os
from pathlib import Path
from struct import Struct
import zlib


HEADER = Struct(">4sBBQ32s")
BASE = Struct(">Q32s")
SPARSE = Struct(">II")
INDEX = Struct(">I")
FULL, LITERAL, XOR = range(3)
CODECS = (
    (1, "zlib-9", lambda data: zlib.compress(data, level=9), zlib.decompress),
    (2, "xz-6", lambda data: lzma.compress(data, preset=6), lzma.decompress),
)
CAPTURE_HOOK = """    const contents = readFileSync(native);
    const stage = {
      'pristine-attenuator-and-control': 'pristine',
      'installed-first-sleep': 'installed',
      'forwarded-and-slept': 'forwarded',
      'revoked-and-slept': 'revoked',
      'after-shutdown': 'shutdown',
    }[step];
    if (stage && (role === 'attenuator' || (role === 'control' && stage === 'pristine'))) {
      assert(!entries.some(entry => entry.path === `${path}-journal`));
      writeFileSync(join(run, 'closed', `${role}-${stage}.sqlite`), contents, {
        flag: 'wx',
        mode: 0o600,
      });
    }
"""


def prepare_capture(source, output):
    """Add copies to the existing harness's inspection of closed SQLite files."""
    text = source.read_text()
    line = CAPTURE_HOOK.splitlines(keepends=True)[0]
    if text.count(line) != 1:
        raise ValueError("Expected one SQLite inspection hook in the source")
    with output.open("x") as stream:
        stream.write(text.replace(line, CAPTURE_HOOK))


def read_sqlite(path):
    for suffix in ("-wal", "-shm", "-journal"):
        if path.with_name(path.name + suffix).exists():
            raise ValueError("Choose a closed SQLite copy without sidecars")
    data = path.read_bytes()
    if data[:16] != b"SQLite format 3\0":
        raise ValueError("Expected a SQLite format 3 database")
    page_size = int.from_bytes(data[16:18], "big")
    if page_size == 1:
        page_size = 65536
    if not 512 <= page_size <= 65536 or page_size & (page_size - 1):
        raise ValueError("Invalid SQLite page size")
    if len(data) % page_size or len(data) < page_size:
        raise ValueError("Expected a whole number of SQLite pages")
    return data, page_size


def xor_bytes(left, right):
    # The integer conversion applies XOR to all corresponding bytes in one operation.
    if len(left) != len(right):
        raise ValueError("XOR needs equal byte lengths")
    return (
        int.from_bytes(left, "little") ^ int.from_bytes(right, "little")
    ).to_bytes(len(right), "little")


def sparse_literals(before, after, block_size):
    records = bytearray()
    count = 0
    for index, offset in enumerate(range(0, len(after), block_size)):
        block = after[offset : offset + block_size]
        if block != before[offset : offset + block_size]:
            records.extend(INDEX.pack(index))
            records.extend(block)
            count += 1
    return SPARSE.pack(block_size, count) + records, count


def aligned_base(base, size):
    return base[:size].ljust(size, b"\0")


def decode(package, base):
    magic, codec, method, size, expected_digest = HEADER.unpack_from(package)
    if magic != b"IHD1":
        raise ValueError("Unknown measurement format")
    start = HEADER.size
    if method != FULL:
        if base is None:
            raise ValueError("Missing base")
        base_size, base_digest = BASE.unpack_from(package, start)
        if len(base) != base_size or sha256(base).digest() != base_digest:
            raise ValueError("Wrong base")
        start += BASE.size
    decompress = next(decompress for code, _, _, decompress in CODECS if code == codec)
    payload = decompress(package[start:])
    if method == FULL:
        data = payload
    elif method == XOR:
        data = xor_bytes(aligned_base(base, size), payload)
    elif method == LITERAL:
        result = bytearray(aligned_base(base, size))
        block_size, count = SPARSE.unpack_from(payload)
        cursor = SPARSE.size
        for _ in range(count):
            (index,) = INDEX.unpack_from(payload, cursor)
            cursor += INDEX.size
            offset = index * block_size
            length = min(block_size, size - offset)
            result[offset : offset + length] = payload[cursor : cursor + length]
            cursor += length
        if cursor != len(payload):
            raise ValueError("Malformed index or literal data")
        data = bytes(result)
    else:
        raise ValueError("Unknown representation")
    if len(data) != size or sha256(data).digest() != expected_digest:
        raise ValueError("Restored database failed length or digest check")
    return data


def reject_bad_delta(package, base):
    wrong_base = base[:-1] + bytes([base[-1] ^ 1])
    mid = len(package) // 2
    corrupt = package[:mid] + bytes([package[mid] ^ 1]) + package[mid + 1 :]
    for label, encoded, candidate in (
        ("missing base", package, None),
        ("wrong base", package, wrong_base),
        ("flipped payload bit", corrupt, base),
        ("truncated stream", package[:-1], base),
    ):
        try:
            decode(encoded, candidate)
        except (ValueError, lzma.LZMAError, zlib.error):
            continue
        raise ValueError(f"Decoder accepted {label}")
    print("Rejected missing and wrong base, flipped payload bit and truncated stream")


def compare(before_path, after_path, restore_path):
    base, base_page_size = read_sqlite(before_path)
    target, page_size = read_sqlite(after_path)
    if base_page_size != page_size:
        raise ValueError("Use databases with the same SQLite page size")
    before = aligned_base(base, len(target))
    pages, page_count = sparse_literals(before, target, page_size)
    blocks, block_count = sparse_literals(before, target, 512)
    small_blocks, small_count = sparse_literals(before, target, 128)
    xor = xor_bytes(before, target)
    print(f"Base {len(base):,} B, target {len(target):,} B, page size {page_size:,} B")
    print(
        f"Changed pages {page_count:,}, changed 512 B blocks {block_count:,}, "
        f"changed 128 B blocks {small_count:,}, nonzero XOR bytes {len(xor) - xor.count(0):,}"
    )
    print(
        f"Uncompressed sparse index bytes (including 8 B header) "
        f"{SPARSE.size + INDEX.size * page_count:,} for pages, "
        f"{SPARSE.size + INDEX.size * block_count:,} for 512 B blocks, "
        f"{SPARSE.size + INDEX.size * small_count:,} for 128 B blocks"
    )
    print(
        "| Codec | Full | Literal pages | Literal 512 B blocks | "
        "Literal 128 B blocks | Aligned XOR |"
    )
    print("| --- | ---: | ---: | ---: | ---: | ---: |")
    base_header = BASE.pack(len(base), sha256(base).digest())
    target_digest = sha256(target).digest()
    smallest_delta = b""
    representations = (
        (FULL, target),
        (LITERAL, pages),
        (LITERAL, blocks),
        (LITERAL, small_blocks),
        (XOR, xor),
    )
    for codec, codec_name, compress, _ in CODECS:
        lengths = []
        for method, payload in representations:
            header = HEADER.pack(b"IHD1", codec, method, len(target), target_digest)
            if method != FULL:
                header += base_header
            package = header + compress(payload)
            if decode(package, base if method != FULL else None) != target:
                raise ValueError("Restored database differs from the target")
            lengths.append(f"{len(package):,}")
            if method != FULL and (not smallest_delta or len(package) < len(smallest_delta)):
                smallest_delta = package
        print("| " + " | ".join((codec_name, *lengths)) + " |")
    reject_bad_delta(smallest_delta, base)
    if restore_path:
        fd = os.open(restore_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "wb") as stream:
            stream.write(decode(smallest_delta, base))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare = commands.add_parser("prepare-capture")
    prepare.add_argument("source", type=Path)
    prepare.add_argument("output", type=Path)
    pair = commands.add_parser("pair")
    pair.add_argument("base", type=Path)
    pair.add_argument("target", type=Path)
    pair.add_argument(
        "--restore", type=Path, help="write the smallest decoded delta to a new file"
    )
    args = parser.parse_args()
    if args.command == "prepare-capture":
        prepare_capture(args.source, args.output)
    else:
        compare(args.base, args.target, args.restore)


if __name__ == "__main__":
    main()
