"""Check the committed object population independently of the point-read process."""

from contextlib import closing
from functools import lru_cache
import sqlite3
import struct


def check_store(database, size, *, point_frontiers=(1, 2), ordinal_base=0, sparse_wake=False):
    uri = database.resolve().as_uri() + "?mode=ro"
    observations = []
    for end in point_frontiers:
        begin = end - 1
        records = database.with_suffix(f".{begin}-{end}.reads").read_bytes()
        pages = database.with_suffix(f".{begin}-{end}.pages").read_bytes()
        assert len(records) == (3_000_000 + 7) // 8
        assert len(pages) == ((3_000_000 + 255) // 256 + 7) // 8
        observations.append((end, records, pages, [0, 0, 0]))

    def was_read(bitmap, index):
        return (bitmap[index // 8] >> (index % 8)) & 1

    with closing(sqlite3.connect(uri, uri=True)) as conn:
        conn.execute("BEGIN")
        (header,) = conn.execute(
            "SELECT namespace, generation, entry_count, next_ordinal FROM mutable_map_header"
        ).fetchall()
        namespace, generation, count, next_ordinal = header
        assert count == size and next_ordinal == ordinal_base + size
        row_count, identities = conn.execute(
            "SELECT count(*), count(DISTINCT substr(value_slot, 11, 4))"
            " FROM mutable_map_row WHERE namespace = ? AND generation = ?",
            (namespace, generation),
        ).fetchone()
        assert row_count == identities == size, (row_count, identities, size)

        # Names in small section 3 are length-prefixed bytes with one-based slot IDs.
        encoded_names, = conn.execute("SELECT bytes FROM small_sections WHERE id = 3").fetchone()
        name_count, = struct.unpack_from(">I", encoded_names)
        names = [None]
        position = 4
        for _ in range(name_count):
            length, = struct.unpack_from(">I", encoded_names, position)
            position += 4
            names.append(encoded_names[position:position + length])
            position += length
        assert position == len(encoded_names)

        @lru_cache(maxsize=8)
        def page_bytes(page):
            row = conn.execute("SELECT bytes FROM slot_pages WHERE page = ?", (page,)).fetchone()
            assert row is not None, page
            return row[0]

        def slot(index):
            # The store uses 256 slots per page and 20 bytes per slot.
            page, offset = divmod(index, 256)
            record = page_bytes(page)[20 * offset:20 * (offset + 1)]
            assert len(record) == 20, index
            return record

        rows = conn.execute(
            "SELECT ordinal, key, value_slot FROM mutable_map_row"
            " WHERE namespace = ? AND generation = ? ORDER BY ordinal",
            (namespace, generation),
        )
        for key, (ordinal, encoded_key, reference) in enumerate(rows, start=1):
            assert ordinal == ordinal_base + key - 1 and encoded_key == b"\0" + struct.pack(">d", key)
            assert len(reference) == 20 and (reference[0], reference[8]) == (10, 5)
            owner_index = int.from_bytes(reference[10:14], "big")
            if key == 1:
                # Each cold restore consults the selected callable. Its record
                # is a positive control for the subsequent zero-read checks.
                assert all(was_read(records, owner_index) for _, records, _, _ in observations)
                continue  # The guest calls the selected closure in the measured process.
            owner = slot(owner_index)
            assert owner[0] == 6  # Instance
            prop_index = int.from_bytes(owner[4:8], "big")
            prop = slot(prop_index)
            # This instance's sole named own slot carries its value's kind.
            assert prop[4:8] == b"\xff" * 4
            assert names[int.from_bytes(prop[2:4], "big")] == (b"unrelated" if key == 2 else b"marker")
            if (prop[0], prop[8]) == (3, 2):
                value = int.from_bytes(prop[10:14], "big", signed=True)
            else:
                assert (prop[0], prop[8]) == (4, 3)
                value = struct.unpack_from(">d", prop, 10)[0]
            assert value == (99 if key == 2 else key), (key, value)
            if key >= 3:
                for _, records, pages, counts in observations:
                    counts[0] += was_read(records, owner_index)
                    counts[1] += was_read(records, prop_index)
                    counts[2] += was_read(pages, owner_index // 256) | was_read(pages, prop_index // 256)
        print(f"verified {identities} distinct stored references and {size - 2} filler markers")
        for end, _, pages, (owners, properties, page_overlap) in observations:
            print(
                f"object wake frontier={end} filler_owner_reads={owners} "
                f"filler_property_reads={properties} filler_objects_in_full_pages={page_overlap}",
                flush=True,
            )
            assert owners == properties == 0, (end, owners, properties)
        for end, _, pages, (_, _, page_overlap) in observations:
            page_count = sum(byte.bit_count() for byte in pages)
            if sparse_wake:
                assert (page_overlap, page_count) == (0, 0), (size, end, page_overlap, page_count)
            else:
                assert page_count <= 2
