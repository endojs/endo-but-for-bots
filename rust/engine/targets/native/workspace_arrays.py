"""Compare canonical array rows from two closed workspace checkpoints."""

from hashlib import sha256
from itertools import chain
from re import fullmatch

from service_sizes import verify_sizes
from service_window import decimal, workers_by_id


# Match encode_array_rows_into and the slot codec in ironhorse-snapshot.
COUNT_BYTES = 4
ROW_HEADER_BYTES = 12
ITEM_BYTES = 24
U32_MAX = (1 << 32) - 1

# Match ARRAY_PAYLOAD_BAND and ARRAY_RESERVE_BAND in ironhorse-store-sqlite.
RESERVE_MIN_PAYLOAD = 1024 * 1024
RESERVE_MAX_PAYLOAD = (1 << 27) - 6


def require(condition, message):
    if not condition:
        raise ValueError(message)


def is_digest(value):
    return isinstance(value, str) and fullmatch(r"[0-9a-f]{64}", value) is not None


def closed_worker(observations, worker, windows):
    """Read the full selected status on both sides of a capture and its control."""
    rows = [
        workers_by_id(observations[index][edge]["status"])[worker]
        for index, edges in windows
        for edge in edges
    ]
    first = rows[0]
    require(first["awake"] is False and first["pending"] is False
            and not first.get("pendingSnapshot") and all(row == first for row in rows),
            "workspace status was not closed and unchanged across the capture")
    return first


def checked_capture(capture, worker, status):
    require(isinstance(capture, dict) and capture.get("workerId") == worker,
            "array capture did not select the measured workspace")
    for field in ("refSha256", "tokenSha256", "arraySha256"):
        require(is_digest(capture.get(field)), f"invalid {field}")
    cut = capture.get("cut")
    require(type(cut) is int and cut == status["journalLength"],
            "checkpoint cut differs from the settled journal position")
    heap_bytes = decimal(capture.get("heapBytes"), "capture heap size")
    require(capture["heapBytes"] == status.get("heapBytes"),
            "capture heap size differs from the closed workspace size")
    array_bytes = capture.get("arrayBytes")
    reserve = capture.get("reserveBytes")
    require(type(array_bytes) is int and type(reserve) is int and reserve >= 0
            and COUNT_BYTES <= array_bytes and array_bytes + reserve <= heap_bytes,
            "invalid array or reserve length")
    in_band = RESERVE_MIN_PAYLOAD <= array_bytes < RESERVE_MAX_PAYLOAD
    require(reserve == 0 or in_band and 2048 <= reserve <= 6144,
            "invalid reserve for this array length")

    rows = capture.get("rows")
    require(isinstance(rows, list) and len(rows) <= U32_MAX, "invalid array rows")
    next_offset = COUNT_BYTES
    previous_owner = -1
    for row in rows:
        require(isinstance(row, list) and len(row) == 4, "invalid array row")
        owner, offset, size, digest = row
        require(type(owner) is int and previous_owner < owner <= U32_MAX,
                "array owners are not strictly ascending u32 values")
        require(type(offset) is int and offset == next_offset,
                "array row offsets are not contiguous")
        require(type(size) is int and ROW_HEADER_BYTES <= size <= ROW_HEADER_BYTES + U32_MAX * ITEM_BYTES
                and (size - ROW_HEADER_BYTES) % ITEM_BYTES == 0,
                "invalid encoded array row length")
        require(is_digest(digest), "invalid array row digest")
        previous_owner = owner
        next_offset += size
    require(next_offset == array_bytes, "array rows do not cover the section")

    if not rows:
        require(capture["arraySha256"] == sha256(bytes(COUNT_BYTES)).hexdigest(),
                "invalid empty array section digest")

    return {
        **{field: capture[field] for field in (
            "tokenSha256", "cut", "heapBytes", "arrayBytes", "arraySha256", "reserveBytes",
        )},
        "rowCount": len(rows),
        "inReserveBand": in_band,
    }


def tally(counter, size):
    counter["rows"] += 1
    counter["bytes"] += size


def compare_rows(before, after):
    # A full row digest includes the owner, so a digest also fixes the row length.
    digests = {}
    for owner, _, size, digest in chain(before, after):
        require(digests.setdefault(digest, (owner, size)) == (owner, size),
                "array row digest reused with a different owner or length")

    before_by_owner = {row[0]: row[1:] for row in before}
    after_by_owner = {row[0]: row[1:] for row in after}
    same = {"rows": 0, "bytes": 0}
    moved = {"rows": 0, "bytes": 0}
    missing = {"rows": 0, "bytes": 0}
    added = {"rows": 0, "bytes": 0}
    changed = {"rows": 0, "beforeBytes": 0, "afterBytes": 0}
    shifts = {}
    for owner, (offset, size, digest) in before_by_owner.items():
        if owner not in after_by_owner:
            tally(missing, size)
            continue
        new_offset, new_size, new_digest = after_by_owner[owner]
        if digest != new_digest:
            changed["rows"] += 1
            changed["beforeBytes"] += size
            changed["afterBytes"] += new_size
        elif offset == new_offset:
            tally(same, size)
        else:
            tally(moved, size)
            delta = new_offset - offset
            tally(shifts.setdefault(delta, {"rows": 0, "bytes": 0}), size)
    for owner, (_, size, _) in after_by_owner.items():
        if owner not in before_by_owner:
            tally(added, size)

    return {
        "unchangedSameOffset": same,
        "unchangedMoved": moved,
        "missing": missing,
        "added": added,
        "changed": changed,
        "shifts": [{"shiftBytes": delta, **shifts[delta]} for delta in sorted(shifts)],
    }


def verify_arrays(observations, captures):
    """Check the one-request trial and compare its two verified array captures."""
    service = verify_sizes(observations)
    worker = service["workerId"]
    require(isinstance(captures, list) and len(captures) == 2,
            "expected a before and after array capture")
    statuses = (
        closed_worker(observations, worker, ((0, ("before", "after")), (1, ("before",)))),
        closed_worker(observations, worker, ((2, ("after",)), (3, ("before", "after")))),
    )
    checkpoints = [
        checked_capture(capture, worker, status)
        for capture, status in zip(captures, statuses)
    ]
    before, after = captures
    require(before["refSha256"] == after["refSha256"], "workspace reference changed")
    require(before["tokenSha256"] != after["tokenSha256"], "checkpoint token did not change")
    require(after["cut"] == before["cut"] + 1, "expected consecutive checkpoint cuts")
    require((before["arraySha256"] == after["arraySha256"]) == (before["rows"] == after["rows"]),
            "array section digests disagree with complete row observations")

    return {
        "workerId": worker,
        "refSha256": before["refSha256"],
        "checkpoints": checkpoints,
        "reserveBandSections": sum(checkpoint["inReserveBand"] for checkpoint in checkpoints),
        **compare_rows(before["rows"], after["rows"]),
        # These are inclusive service/volume counters, independent of row movement.
        "actualWrites": {
            group: [{field: row[field] for field in ("serviceWriteBytes", "volume")}
                    for row in service[group]]
            for group in ("windows", "gaps")
        },
    }
