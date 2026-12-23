"""Check the durable records from the whole-VM interruption vectors."""

import base64
import binascii
import hashlib
import json
import re
from pathlib import PurePosixPath
from typing import NamedTuple


class Checkpoint(NamedTuple):
    token: str
    ref: str
    cut: int
    outbound_base: int
    hub_delivery: int


class Journal(NamedTuple):
    base: int
    end: int
    sha256: str


WAL_CUTS = ("wal-before-sync", "wal-after-sync")
FLUSH_CUTS = ("wal-released", "wal-inflight")
PUBLICATION_CUTS = ("first-delete-before-sync", "first-delete-after-sync",
                    "first-wal-before-sync", "first-wal-after-sync")
INITIAL_CUTS = ("first-fold", "first-rename")
SHORT_APPEND_BYTES = {"effect-no-newline": 1, "effect-partial": 2}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def event(records, name, phase=None):
    record = records.get(name)
    require(isinstance(record, dict) and record.get("event") == name,
            f"missing {name} event")
    if phase is not None:
        require(record.get("phase") == phase, f"expected {phase} boundary")
    return record


def natural(value, field):
    if type(value) is int and value >= 0:
        return value
    if isinstance(value, str) and re.fullmatch(r"0|[1-9][0-9]*", value):
        return int(value)
    raise ValueError(f"invalid {field}")


def checkpoint_token(value):
    return (isinstance(value, str) and re.fullmatch(r"[a-f0-9]{32}", value)
            and int(value, 16) != 0)


def checkpoint(record, pending=False, vat="meta"):
    meta = record[vat]
    fields = meta.get("pendingSnapshot" if pending else "snapshot")
    require(isinstance(fields, dict), "missing checkpoint")
    token, ref = fields.get("token"), fields.get("ref")
    require(checkpoint_token(token), "invalid checkpoint token")
    require(isinstance(ref, str) and ref, "missing checkpoint reference")
    positions = fields if pending else meta
    return Checkpoint(token, ref, natural(fields.get("cut"), "cut"),
                      natural(positions.get("outboundBase"), "outbound base"),
                      natural(positions.get("hubDelivery"), "hub delivery"))


def published(record, expected, label, vat="meta"):
    require("pendingSnapshot" not in record[vat], f"{label}: pending checkpoint")
    require(checkpoint(record, vat=vat) == expected, f"{label}: wrong published checkpoint")


def journal(record, vat="owner"):
    digest_key, base_key, end_key = (
        ("journal", "journalBase", "journalEnd") if vat == "owner"
        else ("recorderJournal", "recorderJournalBase", "recorderJournalEnd")
    )
    digest = record.get(digest_key)
    require(isinstance(digest, str) and re.fullmatch(r"[a-f0-9]{64}", digest),
            f"invalid {vat} journal digest")
    base, end = natural(record.get(base_key), base_key), natural(record.get(end_key), end_key)
    require(base <= end, f"inverted {vat} journal range")
    return Journal(base, end, digest)


def watermark(record):
    return natural(record.get("watermark"), "owner watermark")


def same_owner_state(actual, expected, label):
    require(actual["meta"] == expected["meta"], f"{label}: owner metadata changed")
    require(journal(actual) == journal(expected), f"{label}: owner journal changed")
    require(watermark(actual) == watermark(expected), f"{label}: owner watermark changed")


def closed_owner(record):
    snapshot = checkpoint(record)
    published(record, snapshot, "closed owner")
    state = journal(record)
    require(state.base == state.end == snapshot.cut, "closed owner has a journal suffix")
    require(watermark(record) == snapshot.outbound_base, "closed owner watermark mismatch")
    return snapshot


def increment_index(record, start, end):
    increments = record.get("increments")
    require(isinstance(increments, list) and len(increments) == 1,
            "expected exactly one journal increment")
    index = natural(increments[0], "increment index")
    require(start <= index < end, "increment outside the checkpoint input range")
    return index


def owner_start(record, ref, label, token=None):
    start = record.get("ownerStart")
    require(isinstance(start, dict) and "ref" in start and start["ref"] == ref,
            f"{label}: wrong owner startup reference")
    require(checkpoint_token(start.get("token"))
            and (token is None or start["token"] == token),
            f"{label}: wrong owner startup token")
    return start


def checkpoint_request(record, close, expected=None):
    request = record.get("checkpointRequest")
    require(isinstance(request, dict) and request.get("close") is close
            and checkpoint_token(request.get("token")), "invalid checkpoint request")
    heap = request.get("heap")
    require(isinstance(heap, str) and PurePosixPath(heap).is_absolute(),
            "invalid checkpoint heap path")
    path = PurePosixPath(heap)
    if close:
        require(path.parts[-4:-2] == ("heaps", "incarnations")
                and path.parent.name.startswith("vat-owner-") and path.name == "heap.sqlite",
                "first checkpoint did not target the private owner heap")
    else:
        require(request["token"] == expected.token
                and path.parts[-3:] == ("heaps", "snapshots", f"{expected.ref}.sqlite"),
                "checkpoint request did not target the successor")
    return request


def sqlite_trace(record, phase):
    rows = record.get("sqliteTrace")
    require(isinstance(rows, list) and len(rows) >= 3
            and all(isinstance(row, dict) and row.get("armed") is True
                    and type(row.get("rc")) is int and row["rc"] == 0 for row in rows),
            "missing successful armed SQLite trace")
    *operations, cut = rows
    partial = phase == "published-partial-fold"
    fold = partial or phase in ("first-fold", "published-fold")
    require(cut.get("op") == "cut" and cut.get("boundary") == phase
            and cut.get("role") == ("main" if fold else "wal")
            and cut.get("commit") is (not fold)
            and all(row.get("op") != "cut" for row in operations),
            "wrong SQLite cut witness")
    require(natural(cut.get("pid"), "SQLite writer pid") > 0, "invalid SQLite writer pid")
    size = natural(cut.get("pageSize"), "SQLite page size")
    frame = natural(cut.get("frameOffset"), "WAL frame offset")
    offset = natural(cut.get("offset"), "SQLite cut offset")
    length = natural(cut.get("length"), "SQLite cut length")
    flags = natural(cut.get("syncFlags"), "SQLite cut sync flags")
    database_pages = natural(cut.get("databasePages"), "SQLite database pages")
    require(512 <= size <= 65536 and size & (size - 1) == 0
            and frame >= 32 and (frame - 32) % (24 + size) == 0 and database_pages > 0,
            "invalid commit frame geometry")
    require(flags > 0, "invalid SQLite cut sync flags")
    if fold:
        require((0 < length < size if partial else length == size)
                and offset % size == 0 and offset // size < database_pages,
                "invalid main page write geometry")
    else:
        require(offset == frame and length == 24 + size, "WAL cut does not span its commit frame")

    header = operations[0]
    require(header.get("role") == "wal" and header.get("op") == "write"
            and header.get("offset") == frame and header.get("length") == 24
            and header.get("commit") is True, "missing commit frame header write")
    payload_end = frame + 24
    frame_end = payload_end + size
    completion = None
    for index, row in enumerate(operations[1:], start=1):
        require(row.get("role") == "wal" and row.get("op") == "write"
                and row.get("commit") is False, "missing complete commit frame payload")
        start = natural(row.get("offset"), "WAL write offset")
        length = natural(row.get("length"), "WAL write length")
        require(start == payload_end and 0 < length <= frame_end - payload_end,
                "noncontiguous or oversized commit frame payload")
        payload_end += length
        if payload_end == frame_end:
            completion = index
            break
    require(completion is not None, "missing complete commit frame payload")
    for row in operations[completion + 1:]:
        if row.get("role") == "wal" and row.get("op") == "write":
            start = natural(row.get("offset"), "WAL write offset")
            length = natural(row.get("length"), "WAL write length")
            require(length > 0 and (start + length <= frame or start >= frame_end),
                    "later WAL write overlaps the selected commit frame")

    wal_syncs = [(index, row) for index, row in enumerate(operations)
                 if row.get("op") == "sync" and row.get("role") == "wal"]
    for _, row in wal_syncs:
        require(natural(row.get("flags"), "native WAL sync flags") > 0,
                "invalid native WAL sync flags")
    commit_syncs = [(index, row) for index, row in wal_syncs if row.get("commit") is True]
    main = [(index, row) for index, row in enumerate(operations)
            if row.get("role") == "main" and row.get("op") in ("write", "sync", "fold-start")]
    if phase in ("wal-before-sync", *FLUSH_CUTS):
        require(not wal_syncs and not main,
                "work advanced beyond the pre-sync cut")
        if phase in FLUSH_CUTS:
            require(all(row.get("role") == "wal" and row.get("op") == "write"
                        for row in operations), "unexpected operation before native WAL sync")
    else:
        require(len(commit_syncs) == 1 and completion < commit_syncs[0][0],
                "missing native commit sync after the complete frame")
        if fold:
            commit_sync = commit_syncs[0][0]
            fold_syncs = [(index, row) for index, row in wal_syncs if index > commit_sync]
            require(len(fold_syncs) == 1 and fold_syncs[0][1].get("commit") is False
                    and fold_syncs[0][1]["flags"] == flags,
                    "missing successful fold WAL sync")
            if partial:
                verify_prefix_trace(operations, fold_syncs[0][0], cut)
            else:
                require(len(main) == 2 and fold_syncs[0][0] < main[0][0]
                        and [row["op"] for _, row in main] == ["fold-start", "write"]
                        and main[-1][0] == len(operations) - 1
                        and main[-1][1].get("offset") == offset and main[-1][1].get("length") == size,
                        "cut did not follow the first main page write before sync")
        else:
            require(commit_syncs[0][0] == len(operations) - 1
                    and commit_syncs[0][1]["flags"] == flags and not main,
                    "cut did not immediately follow the native commit sync")
    return rows


def verify_prefix_trace(operations, fold_sync, cut):
    require(all(type(cut.get(k)) is int for k in
                ("pageSize", "databasePages", "offset", "length", "frameOffset"))
            and cut["offset"] > 0 and cut["length"] % 512 == 0,
            "expected a whole-sector prefix beyond the database header page")
    start = fold_sync + 1
    require(all(row.get("role") == "wal" for row in operations[:start])
            and len(operations) >= start + 3
            and all(row.get("role") == "main" and row.get("commit") is False
                    for row in operations[start:])
            and operations[start].get("op") == "fold-start",
            "missing fold start after WAL sync")
    offsets = {cut["offset"]}
    size = cut["pageSize"]
    for row in operations[start + 1:-2]:
        offset = natural(row.get("offset"), "earlier main write offset")
        require(row.get("op") == "write" and row.get("length") == size
                and offset % size == 0 and offset // size < cut["databasePages"]
                and offset not in offsets, "invalid earlier whole page write")
        offsets.add(offset)
    write, sync = operations[-2:]
    require(write.get("op") == "write" and write.get("offset") == cut["offset"]
            and write.get("length") == cut["length"], "wrong injected prefix write")
    require(sync.get("op") == "prefix-sync" and sync.get("offset") == 0
            and sync.get("length") == 0 and sync.get("flags") == 3,
            "missing successful test-only full prefix sync")


def native_flush_result(cut, phase, trace):
    if phase == "wal-inflight":
        require("nativeSync" not in cut, "in-flight WAL sync reported completion")
        return {}

    row = cut.get("nativeSync")
    require(isinstance(row, dict) and row.get("role") == "wal" and row.get("op") == "sync"
            and row.get("commit") is True and row.get("armed") is True
            and all(type(row.get(field)) is int and row[field] == 0 for field in ("offset", "length", "rc")),
            "missing successful released native WAL sync")
    require(type(row.get("flags")) is int
            and row["flags"] == natural(trace[-1]["syncFlags"], "SQLite cut sync flags"),
            "released native WAL sync flags do not match the checkpoint sync")
    return {"native_sync": row}


def verify_checkpoint(phase, seed, interrupted, resolved, recovered, repeated):
    wal_cut = phase in (*WAL_CUTS, *FLUSH_CUTS)
    require(wal_cut or phase in ("checkpoint-intent", "checkpoint-commit",
                                 "promotion-rename", "snapshot"),
            "unknown checkpoint boundary")
    baseline = event(seed, "done")
    predecessor = closed_owner(baseline)
    same_owner_state(event(interrupted, "before"), baseline, "checkpoint clone")
    cut = event(interrupted, "cut", phase)
    cut_journal = journal(cut)
    if phase in ("promotion-rename", "snapshot"):
        require(resolved is None, "snapshot promotion has no pending intent to resolve")
        successor = checkpoint(cut)
        published(cut, successor, "promotion boundary")
        selected = successor
        remount = cut
    else:
        require(checkpoint(cut) == predecessor, "wrong predecessor at checkpoint boundary")
        successor = checkpoint(cut, pending=True)
        require(resolved is not None, "missing second interruption")
        same_owner_state(event(resolved, "before"), cut, "first remount")
        remount = event(resolved, "cut", "checkpoint-recovery")
        chose_predecessor = (phase == "checkpoint-intent"
                             or (phase in ("wal-before-sync", "wal-inflight")
                                 and checkpoint(remount) == predecessor))
        selected = predecessor if chose_predecessor else successor
        published(remount, selected, "resolution boundary")
        require(journal(remount) == cut_journal, "resolution changed the unpruned journal")
        require(watermark(remount) == watermark(cut), "resolution changed the hub watermark")

    require(successor.ref == predecessor.ref and successor.token != predecessor.token,
            "invalid incremental successor")
    require(cut_journal.base == predecessor.cut < successor.cut <= cut_journal.end
            and cut_journal.sha256 != journal(baseline).sha256,
            "checkpoint boundary lacks the unpruned suffix")
    require(successor.outbound_base >= predecessor.outbound_base
            and successor.hub_delivery > predecessor.hub_delivery
            and watermark(cut) == successor.outbound_base, "successor replay position mismatch")
    if phase == "wal-released":
        require(cut_journal.end == successor.cut, "released WAL checkpoint has a replay suffix")
    if wal_cut:
        request = checkpoint_request(cut, close=False, expected=successor)
        trace = sqlite_trace(cut, phase)
        increment = increment_index(cut, predecessor.cut, successor.cut)
        start = owner_start(remount, selected.ref, "checkpoint recovery", selected.token)

    before = event(recovered, "before")
    rename_recovered_intent = (
        phase == "promotion-rename" and "pendingSnapshot" in before["meta"]
    )
    if rename_recovered_intent:
        require(checkpoint(before) == predecessor and checkpoint(before, pending=True) == successor,
                "promotion remount did not retain the exact pending successor")
        require(journal(before) == cut_journal, "promotion remount changed the unpruned journal")
        require(watermark(before) == watermark(cut), "promotion remount changed the hub watermark")
    else:
        same_owner_state(before, remount, "recovery remount")

    ready = event(recovered, "ready")
    published(ready, selected, "checkpoint recovery")
    require(watermark(ready) == watermark(cut), "checkpoint recovery changed the hub watermark")
    ready_journal = journal(ready)
    if rename_recovered_intent:
        # Resolving the remounted intent publishes the successor then trims to its cut.
        require(ready_journal.base == successor.cut and ready_journal.end == cut_journal.end
                and ready_journal.sha256 != cut_journal.sha256,
                "promotion recovery did not trim to the successor cut")
    else:
        require(ready_journal == cut_journal, "checkpoint startup changed the unpruned journal")

    _, replays = verify_reads(recovered, repeated, selected.cut, cut_journal.end - selected.cut)

    result = {
        "phase": phase,
        "selected": "predecessor" if selected == predecessor else "successor",
        "checkpoint": selected._asdict(),
        "hub_watermark": watermark(ready),
        "unpruned_journal_sha256": cut_journal.sha256,
        "recovered_counts": [1, 1],
        "replayed_inputs": replays,
    }
    if phase == "promotion-rename":
        result["promotion_survived"] = not rename_recovered_intent
    if wal_cut:
        result.update(checkpoint_request=request, sqlite_trace=trace, owner_start=start,
                      increment_index=increment)
    if phase in FLUSH_CUTS:
        result.update(native_flush_result(cut, phase, trace))
    return result



def verify_flushes(observations):
    from flush_witness import verify_pending

    require(isinstance(observations, dict) and set(observations) == set(FLUSH_CUTS),
            "expected both WAL flush trials")
    boots = {"seed", "interrupted", "resolved", "recovered", "repeated"}
    for phase, trial in observations.items():
        require(isinstance(trial, dict) and set(trial) == boots
                and all(isinstance(boot, dict) for boot in trial.values()),
                f"{phase}: invalid WAL flush boots")
    require(observations["wal-released"]["seed"] == observations["wal-inflight"]["seed"],
            "WAL flush trials must share one closed seed")

    tags = set()
    results = {}
    for phase in FLUSH_CUTS:
        trial = observations[phase]
        interrupted = trial["interrupted"]
        require(set(interrupted) == {"before", "cut", "pending", "gate"},
                f"{phase}: invalid WAL flush interruption")
        gate = interrupted["gate"]
        tag = gate.get("tag") if isinstance(gate, dict) else None
        require(isinstance(tag, str) and re.fullmatch(r"[0-9a-f]{16}", tag),
                f"{phase}: invalid WAL flush trial tag")
        require(tag not in tags, "WAL flush trials must use distinct tags")
        tags.add(tag)
        events = ["ready", "armed", "go", "held", "pending"]
        if phase == "wal-released":
            events.append("released")
        events.extend(("cut", "killed"))
        require(gate.get("events") == events, f"{phase}: wrong WAL flush gate event order")
        pending = interrupted["pending"]
        require(isinstance(pending, dict) and pending.get("tag") == tag,
                f"{phase}: pending WAL flush witness does not match the gate tag")
        cut = event(interrupted, "cut", phase)
        results[phase] = {
            **verify_checkpoint(phase, **trial),
            "gate": gate,
            "pending": verify_pending(pending, cut),
        }

    return results


def replayed_inputs(record, expected, label):
    actual = record.get("replayedInputs")
    require(type(actual) is int and actual == expected,
            f"{label}: expected {expected} replayed inputs, got {actual!r}")
    return actual


def verify_reads(recovered, repeated, minimum_cut, expected_replay):
    recovered_replay = replayed_inputs(event(recovered, "ready"), expected_replay, "recovery")
    done = event(recovered, "done")
    require(natural(done.get("count"), "recovered count") == 1, "recovered count is not one")
    snapshot = closed_owner(done)
    require(snapshot.cut >= minimum_cut, "graceful stop moved the checkpoint cut back")
    repeat_before = event(repeated, "before")
    repeat_ready = event(repeated, "ready")
    same_owner_state(repeat_before, done, "ordinary restart remount")
    same_owner_state(repeat_ready, repeat_before, "ordinary startup")
    repeated_replay = replayed_inputs(repeat_ready, 0, "ordinary startup")
    require(natural(event(repeated, "done").get("count"), "repeated count") == 1,
            "ordinary restart count is not one")
    return snapshot, [recovered_replay, repeated_replay]


def verify_published_fold(seed, interrupted, recovered, repeated):
    return verify_fold(seed, interrupted, recovered, repeated, "published-fold")


def verify_partial_fold(seed, interrupted, recovered, repeated):
    result = verify_fold(seed, interrupted, recovered, repeated, "published-partial-fold")
    witness = interrupted["cut"].get("partialPage")
    remount = recovered["before"].get("partialPage")
    require(isinstance(witness, dict) and isinstance(remount, dict),
            "missing cut or remount partial page evidence")
    cut = result["sqlite_trace"][-1]
    size, offset, split = cut["pageSize"], cut["offset"], cut["length"]
    identity = {"heap": result["checkpoint_request"]["heap"], "pageSize": size, "offset": offset}
    for key, value in identity.items():
        require(witness.get(key) == value and remount.get(key) == value,
                f"wrong partial page {key}")
    frames = witness.get("frames")
    page = offset // size + 1
    require(isinstance(frames, list) and all(type(n) is int and 0 < n <= 0xfffffffe
                                             for n in frames)
            and len(frames) == 1 + (cut["frameOffset"] - 32) // (size + 24)
            and page in frames, "wrong committed WAL frame list")
    last = len(frames) - 1 - frames[::-1].index(page)
    frame = 32 + last * (size + 24)
    require(witness.get("frameOffset") == frame, "wrong WAL frame for selected page")

    def page_bytes(field):
        value = witness.get(field)
        require(isinstance(value, str) and len(value) == size * 2
                and re.fullmatch(r"[0-9a-fA-F]+", value), f"invalid {field}")
        return bytes.fromhex(value)

    old = page_bytes("oldHex")
    target = page_bytes("targetHex")
    mixed = target[:split] + old[split:]
    require(mixed != old and mixed != target, "mixed page equals a complete page")
    digest = hashlib.sha256(mixed).hexdigest()
    require(witness.get("mainSha256") == remount.get("mainSha256") == digest,
            "mixed page did not survive at the selected offset")
    wal = witness.get("walSha256")
    require(isinstance(wal, str) and re.fullmatch(r"[a-f0-9]{64}", wal)
            and remount.get("walSha256") == wal, "WAL changed on remount")
    result["partial_page"] = {**identity, "split": split, "frameOffset": frame,
                              "mainSha256": digest, "walSha256": wal}
    return result


def verify_fold(seed, interrupted, recovered, repeated, phase):
    baseline = event(seed, "done")
    predecessor = closed_owner(baseline)
    require(natural(baseline.get("count"), "seed count") == 0,
            "published seed count is not zero")
    clone = event(interrupted, "before")
    same_owner_state(clone, baseline, "published fold clone")
    require(all(record.get("increments") == [] for record in (baseline, clone)),
            "published seed or clone contains an increment")

    cut = event(interrupted, "cut", phase)
    successor = closed_owner(cut)
    trimmed = journal(cut)
    require(cut.get("increments") == [], "published fold retained an increment")
    require(successor.ref == predecessor.ref and successor.token != predecessor.token,
            "invalid incremental successor")
    require(successor.outbound_base >= predecessor.outbound_base
            and successor.hub_delivery > predecessor.hub_delivery,
            "successor replay position mismatch")
    request = checkpoint_request(cut, close=False, expected=successor)
    trace = sqlite_trace(cut, phase)
    predecessor_start = owner_start(cut, predecessor.ref, "interrupted owner", predecessor.token)
    before_trim = cut.get("beforeTrim")
    require(isinstance(before_trim, dict), "missing pre-trim journal")
    full = journal(before_trim)
    require(full.base == predecessor.cut < successor.cut == full.end
            and full.sha256 != journal(baseline).sha256 and full.sha256 != trimmed.sha256,
            "published fold lacks the pre-trim journal")
    index = increment_index(before_trim, predecessor.cut, successor.cut)

    before = event(recovered, "before")
    ready = event(recovered, "ready")
    same_owner_state(before, cut, "published fold remount")
    same_owner_state(ready, before, "published fold startup")
    require(before.get("increments") == ready.get("increments") == [],
            "published fold recovery retained an increment")
    snapshot, replays = verify_reads(recovered, repeated, successor.cut, 0)
    require(snapshot.ref == successor.ref, "graceful stop replaced the stable heap")

    def resumed_owner(records, expected, label):
        # A lazy owner may first start on the count request, after daemon ready.
        ready = event(records, "ready")
        done = event(records, "done")
        if ready.get("ownerStart") is not None:
            start = owner_start(ready, expected.ref, label, expected.token)
            if done.get("ownerStart") is not None:
                owner_start(done, expected.ref, label, expected.token)
            return start
        return owner_start(done, expected.ref, label, expected.token)

    return {
        "phase": phase,
        "selected": "successor",
        "checkpoint": successor._asdict(),
        "checkpoint_request": request,
        "hub_watermark": watermark(cut),
        "before_trim_journal": full._asdict(),
        "trimmed_journal": trimmed._asdict(),
        "increment_index": index,
        "sqlite_trace": trace,
        "predecessor_start": predecessor_start,
        "recovery_start": resumed_owner(recovered, successor, "published fold recovery"),
        "restart_start": resumed_owner(repeated, snapshot, "ordinary restart"),
        "recovered_counts": [1, 1],
        "replayed_inputs": replays,
    }


def unpublished(record):
    meta = record.get("meta")
    require(isinstance(meta, dict) and meta.get("snapshot") is None
            and "pendingSnapshot" not in meta, "unexpected checkpoint before first publication")


def heap_refs(record):
    refs = record.get("heapRefs")
    require(isinstance(refs, list)
            and all(isinstance(ref, str) and re.fullmatch(r"[a-f0-9]{64}", ref) for ref in refs)
            and refs == sorted(set(refs)), "invalid stable heap references")
    return refs


def first_rename(record, request):
    rename = record.get("rename")
    require(isinstance(rename, dict) and rename.get("source") == request["heap"]
            and isinstance(rename.get("destination"), str), "missing first rename witness")
    ref = hashlib.sha256(request["token"].encode()).hexdigest()
    destination = PurePosixPath(rename["destination"])
    heap_root = PurePosixPath(request["heap"]).parents[2]
    require(destination == heap_root / "snapshots" / f"{ref}.sqlite"
            and ref in heap_refs(record), "wrong first rename destination")
    return rename, ref


def publication_trace(record, phase):
    _, mode, side, _ = phase.split("-")
    rows = record.get("sqliteTrace")
    require(isinstance(rows, list) and len(rows) == (3 if side == "after" else 2)
            and all(isinstance(row, dict) for row in rows), "wrong publication trace length or rows")
    cut = rows[-1]
    pid, flags = cut.get("pid"), cut.get("syncFlags")
    require(type(pid) is int and pid > 0 and type(flags) is int and flags > 0,
            "invalid publication writer pid or sync flags")
    common = {"role": "main", "armed": True, "rc": 0, "stage": f"before-{mode}"}
    version = 1 if mode == "delete" else 2
    expected = [{**common, "op": "write", "offset": 0, "length": 4096,
                 "writeVersion": version, "readVersion": version}]
    if side == "after":
        expected.append({**common, "op": "sync", "syncFlags": flags})
    expected.append({**common, "op": "cut", "boundary": phase, "pid": pid, "syncFlags": flags})
    for row, witness in zip(rows, expected, strict=True):
        require(row == witness and all(type(row[key]) is type(value) for key, value in witness.items()),
                "wrong publication SQLite witness")
    return rows


def verify_publication_power(observations):
    require(isinstance(observations, dict) and set(observations) == set(PUBLICATION_CUTS),
            "expected all four first publication cuts")
    results = {}
    for phase in PUBLICATION_CUTS:
        trial = observations[phase]
        require(isinstance(trial, dict) and set(trial) == {"seed", "interrupted", "recovered", "repeated"},
                "missing or unexpected first publication boots")
        require(trial["seed"] == observations[PUBLICATION_CUTS[0]]["seed"],
                "first publication cuts must share one unpublished seed")
        results[phase] = verify_initial_checkpoint(phase, **trial)
    return results


def verify_initial_checkpoint(phase, seed, interrupted, recovered, repeated):
    require(phase in (*INITIAL_CUTS, *PUBLICATION_CUTS), "unknown first checkpoint boundary")
    baseline = event(seed, "done")
    unpublished(baseline)
    require(natural(baseline.get("count"), "seed count") == 0, "unpublished seed count is not zero")
    initial_journal = journal(baseline)
    require(initial_journal.base == 0 < initial_journal.end and baseline.get("increments") == [],
            "unpublished seed needs a full journal with no increments")
    clone = event(interrupted, "before")
    same_owner_state(clone, baseline, "unpublished clone")
    require(clone.get("increments") == [], "unpublished clone already contains an increment")
    cut = event(interrupted, "cut", phase)
    unpublished(cut)
    full = journal(cut)
    require(full.base == 0 and full.end > initial_journal.end
            and full.sha256 != initial_journal.sha256, "first checkpoint lacks the full journal")
    index = increment_index(cut, initial_journal.end, full.end)
    request = checkpoint_request(cut, close=True)
    before = event(recovered, "before")
    ready = event(recovered, "ready")
    same_owner_state(before, cut, "first checkpoint remount")
    same_owner_state(ready, before, "first checkpoint startup")
    require(increment_index(before, 0, full.end) == index
            and increment_index(ready, 0, full.end) == index, "first checkpoint increment changed")
    snapshot, replays = verify_reads(recovered, repeated, full.end, full.end)
    fresh = owner_start(event(recovered, "done"), None, "first checkpoint recovery")
    require(fresh["token"] != request["token"], "first recovery reused the interrupted heap")
    resumed = owner_start(event(repeated, "done"), snapshot.ref, "ordinary restart", snapshot.token)
    require(snapshot.token != request["token"] and snapshot.ref in heap_refs(event(recovered, "done")),
            "first recovery did not publish a fresh heap")
    result = {
        "phase": phase,
        "checkpoint": snapshot._asdict(),
        "checkpoint_request": request,
        "hub_watermark": watermark(cut),
        "unpruned_journal_sha256": full.sha256,
        "increment_index": index,
        "recovery_start": fresh,
        "restart_start": resumed,
        "recovered_counts": [1, 1],
        "replayed_inputs": replays,
    }
    if phase == "first-fold":
        result["sqlite_trace"] = sqlite_trace(cut, phase)
    elif phase in PUBLICATION_CUTS:
        result["sqlite_trace"] = publication_trace(cut, phase)
        refs = heap_refs(baseline)
        require(all(heap_refs(record) == refs for record in (clone, cut, before, ready))
                and snapshot.ref not in refs, "stable heaps changed before first publication")
    else:
        rename, orphan = first_rename(cut, request)
        require(orphan not in heap_refs(baseline) and snapshot.ref != orphan,
                "first recovery reused an unpublished heap")
        result.update(rename=rename, orphan_ref=orphan, orphan_survived=orphan in heap_refs(before))
    return result


def frame_bytes(b64):
    require(isinstance(b64, str), "missing frame encoding")
    try:
        raw = base64.b64decode(b64, validate=True)
    except (ValueError, binascii.Error) as error:
        raise ValueError("invalid frame encoding") from error
    require(raw, "empty frame")
    return raw


def source_batch(record, first_sequence):
    events = record.get("sourceEvents")
    require(isinstance(events, list) and len(events) == 2
            and [row.get("event") for row in events] == ["dispatch", "batch"],
            "expected exactly one source dispatch and batch")
    dispatch, batch = events
    owner = dispatch.get("workerId")
    source = frame_bytes(record.get("sourceInput"))
    require(isinstance(owner, str) and owner and owner == batch.get("workerId")
            and source == frame_bytes(dispatch.get("b64")),
            "source dispatch does not match the journal input")
    frames = batch.get("frames")
    require(isinstance(frames, list) and frames, "missing observed source frames")
    numbered = [(frame_bytes(frame.get("b64")), natural(frame.get("sequenceNumber"), "source sequence"))
                for frame in frames]
    require([sequence for _, sequence in numbered]
            == list(range(first_sequence, first_sequence + len(numbered))),
            "source batch sequences are not contiguous")
    return owner, source, numbered


def recorder_header(record):
    digest = record.get("recorderHeader")
    require(isinstance(digest, str) and re.fullmatch(r"[a-f0-9]{64}", digest),
            "invalid recorder header digest")
    return digest


def frames(record, field):
    rows = record.get(field)
    require(isinstance(rows, list), f"missing {field}")
    result = []
    for row in rows:
        require(isinstance(row, dict), f"invalid {field} frame")
        raw = frame_bytes(row.get("b64"))
        sequence = row.get("hubSequence")
        if field == "queue" and sequence in (None, ""):
            sequence = 0
        else:
            sequence = natural(sequence, "destination sequence")
        result.append((raw, sequence))
    return result


def delivery(record):
    return natural(record.get("recorderDelivery"), "recorder delivery")


def marker_indices(record):
    indices = record.get("markerIndices")
    require(isinstance(indices, list), "missing recorder marker indices")
    parsed = [natural(index, "marker index") for index in indices]
    state = journal(record, vat="recorder")
    require(all(state.base <= index < state.end for index in parsed),
            "marker index outside the recorder journal")
    require(all(left < right for left, right in zip(parsed, parsed[1:])),
            "out-of-order or duplicate marker indices")
    return parsed


def same_effect_context(actual, expected, label):
    same_owner_state(actual, expected, label)
    require(actual["recorderMeta"] == expected["recorderMeta"],
            f"{label}: recorder metadata changed")
    require(recorder_header(actual) == recorder_header(expected), f"{label}: recorder header changed")
    require(actual.get("sourceInput") == expected.get("sourceInput"), f"{label}: source input changed")
    require(delivery(actual) == delivery(expected), f"{label}: recorder delivery changed")
    require(frames(actual, "queue") == frames(expected, "queue"), f"{label}: queue changed")


def same_effect_state(actual, expected, label):
    same_effect_context(actual, expected, label)
    require(journal(actual, vat="recorder") == journal(expected, vat="recorder"),
            f"{label}: recorder journal changed")
    require(frames(actual, "markers") == frames(expected, "markers"), f"{label}: markers changed")
    require(marker_indices(actual) == marker_indices(expected), f"{label}: marker indices changed")


def guest_effects(record):
    require(natural(record.get("count"), "count") == 1, "effect count is not one")
    require(record.get("names") == ["sync", "job", "nested"], "wrong guest marker order or count")


def closed_effect_state(record):
    closed_owner(record)
    recorder = checkpoint(record, vat="recorderMeta")
    published(record, recorder, "closed recorder", vat="recorderMeta")
    state = journal(record, vat="recorder")
    require(state.base == state.end == recorder.cut and state.sha256 == recorder_header(record),
            "closed recorder has a journal suffix")
    require(delivery(record) == recorder.hub_delivery, "closed recorder delivery mismatch")
    require(not frames(record, "queue") and not frames(record, "markers")
            and not marker_indices(record), "closed effect state still contains marker work")
    return recorder


def check_accepted_queue(record, accepted, label):
    # The hub persists before each send and can defer removal of the final
    # accepted entry until the next write. The retained entry keeps its identity.
    queued = frames(record, "queue")
    require(not queued or queued == accepted[-1:],
            f"{label}: queue contains work other than the last accepted marker")


def compare_marker_prefix(record, accepted, indices, count, label):
    require(frames(record, "markers") == accepted[:count],
            f"{label}: wrong destination marker bytes or sequences")
    require(marker_indices(record) == indices[:count], f"{label}: wrong marker positions")


def complete_append_survived(baseline, cut, remount, accepted, indices):
    seed_journal = journal(baseline, vat="recorder")
    cut_journal = journal(cut, vat="recorder")
    require(cut_journal.base == seed_journal.base and cut_journal.end == seed_journal.end + 1
            and cut_journal.sha256 != seed_journal.sha256
            and recorder_header(cut) == seed_journal.sha256,
            "effect boundary needs exactly one line after the unchanged header")
    compare_marker_prefix(cut, accepted, indices, 1, "effect boundary")

    remounted_journal = journal(remount, vat="recorder")
    require(remounted_journal in (seed_journal, cut_journal)
            and recorder_header(remount) == seed_journal.sha256,
            "only the first complete marker line may change across remount")
    survived = remounted_journal == cut_journal
    compare_marker_prefix(remount, accepted, indices, int(survived), "effect remount")
    return survived


def journal_line(entry):
    return json.dumps(entry, separators=(",", ":")).encode() + b"\n"


def check_recorder_image(record, base, header_digest, image, accepted, indices, count, label):
    digest = hashlib.sha256(image).hexdigest()
    require(journal(record, vat="recorder") == Journal(base, base + count, digest),
            f"{label}: wrong recorder journal image or positions")
    require(recorder_header(record) == header_digest, f"{label}: wrong recorder header")
    require(record.get("recorderTerminated") is image.endswith(b"\n"),
            f"{label}: wrong recorder terminal newline")
    compare_marker_prefix(record, accepted, indices, count, label)
    return digest


def verify_repair_rename(sync_cut, recorder_id):
    repair = sync_cut.get("repair")
    require(isinstance(repair, dict) and repair.get("recorderId") == recorder_id
            and repair.get("synced") is True, "missing synced recorder repair witness")
    destination = f"/state/daemon/workers/{recorder_id}/journal.jsonl"
    require(repair.get("destination") == destination, "wrong recorder repair destination")
    scratch = repair.get("scratch")
    uuid = r"[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}"
    require(isinstance(scratch, str)
            and re.fullmatch(re.escape(destination) + rf"\.{uuid}\.tmp", scratch),
            "wrong recorder repair scratch path")
    return repair


def verify_short_journal(phase, baseline, expected, cut, remount, sync_cut, post_sync, ready,
                         accepted, indices):
    witness = writeback_witness(cut)
    repair = verify_repair_rename(sync_cut, baseline["recorderId"])
    base = journal(baseline, vat="recorder").base
    header = journal_line({"base": base})
    header_digest = hashlib.sha256(header).hexdigest()
    lines = [journal_line({"b64": base64.b64encode(raw).decode("ascii"), "hubSequence": str(sequence)})
             for raw, sequence in accepted]
    omitted = SHORT_APPEND_BYTES[phase]
    short = header + lines[0][:-omitted]
    retained_count = int(omitted == 1)
    repaired = header + b"".join(lines[:retained_count])
    complete = header + b"".join(lines)

    check_recorder_image(baseline, base, header_digest, header, accepted, indices, 0, "effect seed")
    for record, label in ((cut, "short append boundary"), (remount, "short append remount")):
        short_digest = check_recorder_image(
            record, base, header_digest, short, accepted, indices, retained_count, label)
    repaired_digest = check_recorder_image(
        sync_cut, base, header_digest, repaired, accepted, indices, retained_count, "repair rename boundary")

    remount_digest = journal(post_sync, vat="recorder").sha256
    require(remount_digest in (short_digest, repaired_digest), "unexpected recorder image after repair remount")
    repair_survived = remount_digest == repaired_digest
    check_recorder_image(post_sync, base, header_digest, repaired if repair_survived else short,
                         accepted, indices, retained_count, "repair remount")

    for record, label in ((expected, "short append control"), (ready, "short append recovery")):
        recovered_digest = check_recorder_image(
            record, base, header_digest, complete, accepted, indices, len(accepted), label)

    return {
        "writeback": witness,
        "repair": repair,
        "repair_survived": repair_survived,
        "short_journal_sha256": short_digest,
        "repaired_journal_sha256": repaired_digest,
        "second_remount_journal_sha256": remount_digest,
        "recovered_journal_sha256": recovered_digest,
    }


def verify_effects(seed, control, interrupted, recovered, repeated, *, sync,
                   phase="failed-destination-append", delayed_repair=False):
    baseline = event(seed, "done")
    recorder = closed_effect_state(baseline)
    predecessor = checkpoint(baseline)
    same_effect_state(event(control, "before"), baseline, "control clone")
    same_effect_state(event(interrupted, "before"), baseline, "effect clone")

    expected = event(control, "ready")
    accepted = frames(expected, "markers")
    sequences = [sequence for _, sequence in accepted]
    first_sequence = recorder.hub_delivery + 1
    require(sequences == list(range(first_sequence, first_sequence + 3)),
            "control did not accept three consecutive destination sequences")
    indices = marker_indices(expected)
    require(len(indices) == len(accepted), "control marker indices do not match the journal")
    check_accepted_queue(expected, accepted, "control")
    first_source_sequence = predecessor.outbound_base + 1
    expected_batch = source_batch(expected, first_source_sequence)
    last_source_sequence = expected_batch[2][-1][1]
    require(len(expected_batch[2]) >= len(accepted), "control source batch lacks marker frames")
    guest_effects(event(control, "done"))

    short_append = phase in SHORT_APPEND_BYTES
    require(short_append or phase == "failed-destination-append", "unknown destination append boundary")
    cut = event(interrupted, "cut", phase)
    remount = event(sync, "before")
    recovery_phase = "effect-repair-rename" if short_append else "effect-recovery-sync"
    sync_cut = event(sync, "cut", recovery_phase)
    post_sync = event(recovered, "before")
    ready = event(recovered, "ready")
    for label, state in (("control", expected), ("effect boundary", cut),
                         ("effect remount", remount), ("effect recovery", ready)):
        published(state, predecessor, label)
        published(state, recorder, label, vat="recorderMeta")
        source_journal = journal(state)
        require(source_journal.base == predecessor.cut < source_journal.end,
                f"{label}: missing source journal suffix")
        require(watermark(state) == last_source_sequence, f"{label}: wrong source watermark")

    for label, state in (("effect boundary", cut), ("effect recovery", ready)):
        require(source_batch(state, first_source_sequence) == expected_batch,
                f"{label}: source input or numbered batch changed")

    for label, state in (("effect boundary", cut), ("effect remount", remount)):
        queued = frames(state, "queue")
        require([raw for raw, _ in queued] == [raw for raw, _ in accepted],
                f"{label}: wrong queued marker batch")
        require(queued[0] == accepted[0], f"{label}: wrong destination queue head")
        require(all(sequence in (0, accepted[index][1])
                    for index, (_, sequence) in enumerate(queued[1:], start=1)),
                f"{label}: wrong assigned tail sequence")
        require(delivery(state) == first_sequence, f"{label}: wrong recorder delivery position")

    same_owner_state(remount, cut, "effect remount")
    require(remount["recorderMeta"] == cut["recorderMeta"], "effect remount changed recorder metadata")
    require(frame_bytes(remount.get("sourceInput")) == expected_batch[1],
            "effect remount changed the source input")
    require(frames(remount, "queue") == frames(cut, "queue"), "effect remount changed the queued batch")
    if short_append:
        same_effect_context(sync_cut, remount, "repair rename boundary")
        same_effect_context(post_sync, sync_cut, "repair remount")
        if not delayed_repair:
            require("writeback" not in sync_cut, "repair rename interruption had a writeback dwell")
        journal_result = verify_short_journal(
            phase, baseline, expected, cut, remount, sync_cut, post_sync, ready, accepted, indices)
        if delayed_repair:
            journal_result["repair_writeback"] = writeback_witness(sync_cut)
    else:
        survived = complete_append_survived(baseline, cut, remount, accepted, indices)
        same_effect_state(sync_cut, remount, "effect recovery sync cut")
        same_effect_state(post_sync, sync_cut, "post-sync remount")
        journal_result = {"first_line_survived": survived}

    check_accepted_queue(ready, accepted, "effect recovery")
    compare_marker_prefix(ready, accepted, indices, 3, "effect recovery")
    require(delivery(ready) == delivery(expected) >= sequences[-1],
            "recovery has the wrong recorder delivery position")

    done = event(recovered, "done")
    guest_effects(done)
    closed_effect_state(done)
    before = event(repeated, "before")
    same_effect_state(before, done, "ordinary effect restart remount")
    repeat_ready = event(repeated, "ready")
    same_effect_state(repeat_ready, before, "ordinary effect startup")
    require(repeat_ready.get("sourceEvents") == [], "ordinary restart replayed source events")
    guest_effects(event(repeated, "done"))

    return {
        "phase": phase,
        **journal_result,
        "source_watermark": last_source_sequence,
        "destination_sequences": sequences,
        "marker_indices": indices,
        "recovered_counts": [1, 1],
    }


def writeback_witness(cut):
    witness = cut.get("writeback")
    require(isinstance(witness, dict), "missing writeback witness")
    for field in ("elapsedMs", "dirtyExpireCentisecs", "dirtyWritebackCentisecs"):
        value = witness.get(field)
        require(type(value) is int and value >= 0, f"invalid writeback {field}")
    require(witness["elapsedMs"] >= 45_000, "writeback dwell was shorter than 45 seconds")
    require(witness.get("stoppedBefore") is True and witness.get("stoppedAfter") is True,
            "daemon was not observed stopped on both sides of the writeback dwell")
    return witness


def orphan_digest(record, ref, label):
    digests = record.get("heapDigests")
    digest = digests.get(ref) if isinstance(digests, dict) else None
    require(isinstance(digest, str) and re.fullmatch(r"[a-f0-9]{64}", digest),
            f"{label}: missing or invalid orphan heap digest")
    return digest


def verify_writeback(observations):
    rename_phase, append_phase = "first-rename", "failed-destination-append"
    require(isinstance(observations, dict) and set(observations) == {rename_phase, append_phase},
            "expected both writeback trials")
    rename, append = observations[rename_phase], observations[append_phase]
    common_boots = {"seed", "interrupted", "recovered", "repeated"}
    require(isinstance(rename, dict) and set(rename) == common_boots,
            "invalid first rename writeback boots")
    require(isinstance(append, dict) and set(append) == common_boots | {"control", "sync"},
            "invalid destination append writeback boots")

    rename_cut = event(rename["interrupted"], "cut", rename_phase)
    rename_witness = writeback_witness(rename_cut)
    renamed = verify_initial_checkpoint(rename_phase, **rename)
    require(renamed["orphan_survived"], "unpublished heap did not survive writeback trial")
    ref = renamed["orphan_ref"]
    digest = orphan_digest(rename_cut, ref, "first rename boundary")
    require(orphan_digest(event(rename["recovered"], "before"), ref, "first rename remount")
            == digest, "unpublished heap bytes changed on remount")

    append_cut = event(append["interrupted"], "cut", append_phase)
    append_witness = writeback_witness(append_cut)
    appended = verify_effects(**append)
    require(appended["first_line_survived"], "first recorder line did not survive writeback trial")
    sync_cut = event(append["sync"], "cut", "effect-recovery-sync")
    require("writeback" not in sync_cut, "recovery sync interruption had a writeback dwell")
    for label, record in (
        ("destination append boundary", append_cut),
        ("destination remount", event(append["sync"], "before")),
        ("recovery sync boundary", sync_cut),
        ("post-sync remount", event(append["recovered"], "before")),
    ):
        require(record.get("recorderTerminated") is True,
                f"{label}: recorder journal is missing its final newline")

    return {
        rename_phase: {**renamed, "writeback": rename_witness, "orphan_sha256": digest},
        append_phase: {
            **appended,
            "writeback": append_witness,
            "recorder_journal_sha256": journal(append_cut, vat="recorder").sha256,
        },
    }



def _verify_short_appends(observations, *, delayed_repair):
    require(isinstance(observations, dict) and set(observations) == set(SHORT_APPEND_BYTES),
            "expected both short append trials")
    boots = {"seed", "control", "interrupted", "sync", "recovered", "repeated"}
    for phase, trial in observations.items():
        require(isinstance(trial, dict) and set(trial) == boots, f"{phase}: invalid short append boots")
    no_newline, partial = (observations[phase] for phase in SHORT_APPEND_BYTES)
    require(no_newline["seed"] == partial["seed"] and no_newline["control"] == partial["control"],
            "short append trials must share one seed and control")

    recorder_id = event(no_newline["seed"], "done").get("recorderId")
    require(isinstance(recorder_id, str) and re.fullmatch(r"[a-f0-9]{32}", recorder_id),
            "invalid short append recorder ID")
    for phase, trial in observations.items():
        for boot in trial.values():
            require(isinstance(boot, dict) and all(isinstance(record, dict)
                    and record.get("recorderId") == recorder_id for record in boot.values()),
                    f"{phase}: recorder ID changed")

    return {
        phase: verify_effects(**observations[phase], phase=phase, delayed_repair=delayed_repair)
        for phase in SHORT_APPEND_BYTES
    }


def verify_short_appends(observations):
    return _verify_short_appends(observations, delayed_repair=False)


def verify_repair_writeback(observations):
    checks = _verify_short_appends(observations, delayed_repair=True)
    for phase, check in checks.items():
        require(check["repair_survived"], f"{phase}: repaired recorder journal did not survive writeback trial")
    return checks
