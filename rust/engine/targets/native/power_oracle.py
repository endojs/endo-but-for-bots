"""Check the durable records from the whole-VM interruption vectors."""

import base64
import binascii
import re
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


def checkpoint(record, pending=False, vat="meta"):
    meta = record[vat]
    fields = meta.get("pendingSnapshot" if pending else "snapshot")
    require(isinstance(fields, dict), "missing checkpoint")
    token, ref = fields.get("token"), fields.get("ref")
    require(isinstance(token, str) and re.fullmatch(r"[a-f0-9]{32}", token)
            and int(token, 16) != 0, "invalid checkpoint token")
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


def verify_checkpoint(phase, seed, interrupted, resolved, recovered, repeated):
    require(phase in ("checkpoint-intent", "checkpoint-commit", "promotion-rename", "snapshot"),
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
        selected = predecessor if phase == "checkpoint-intent" else successor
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

    done = event(recovered, "done")
    require(natural(done.get("count"), "recovered count") == 1, "recovered count is not one")
    require(closed_owner(done).cut >= selected.cut, "graceful stop moved the checkpoint cut back")
    repeat_before = event(repeated, "before")
    repeat_ready = event(repeated, "ready")
    same_owner_state(repeat_before, done, "ordinary restart remount")
    same_owner_state(repeat_ready, repeat_before, "ordinary startup")
    require(natural(event(repeated, "done").get("count"), "repeated count") == 1,
            "ordinary restart count is not one")

    result = {
        "phase": phase,
        "selected": "predecessor" if selected == predecessor else "successor",
        "checkpoint": selected._asdict(),
        "hub_watermark": watermark(ready),
        "unpruned_journal_sha256": cut_journal.sha256,
        "recovered_counts": [1, 1],
    }
    if phase == "promotion-rename":
        result["promotion_survived"] = not rename_recovered_intent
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


def same_effect_state(actual, expected, label):
    same_owner_state(actual, expected, label)
    require(actual["recorderMeta"] == expected["recorderMeta"],
            f"{label}: recorder metadata changed")
    require(journal(actual, vat="recorder") == journal(expected, vat="recorder"),
            f"{label}: recorder journal changed")
    require(recorder_header(actual) == recorder_header(expected), f"{label}: recorder header changed")
    require(actual.get("sourceInput") == expected.get("sourceInput"), f"{label}: source input changed")
    require(delivery(actual) == delivery(expected), f"{label}: recorder delivery changed")
    for field in ("queue", "markers"):
        require(frames(actual, field) == frames(expected, field), f"{label}: {field} changed")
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


def verify_effects(seed, control, interrupted, recovered, repeated, *, sync):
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

    phase = "failed-destination-append"
    cut = event(interrupted, "cut", phase)
    remount = event(sync, "before")
    sync_cut = event(sync, "cut", "effect-recovery-sync")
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

    seed_journal = journal(baseline, vat="recorder")
    cut_journal = journal(cut, vat="recorder")
    require(cut_journal.base == seed_journal.base and cut_journal.end == seed_journal.end + 1
            and cut_journal.sha256 != seed_journal.sha256
            and recorder_header(cut) == seed_journal.sha256,
            "effect boundary needs exactly one line after the unchanged header")
    compare_marker_prefix(cut, accepted, indices, 1, "effect boundary")

    same_owner_state(remount, cut, "effect remount")
    require(remount["recorderMeta"] == cut["recorderMeta"], "effect remount changed recorder metadata")
    require(frame_bytes(remount.get("sourceInput")) == expected_batch[1],
            "effect remount changed the source input")
    require(frames(remount, "queue") == frames(cut, "queue"), "effect remount changed the queued batch")
    remounted_journal = journal(remount, vat="recorder")
    require(remounted_journal in (seed_journal, cut_journal)
            and recorder_header(remount) == seed_journal.sha256,
            "only the first complete marker line may change across remount")
    survived = remounted_journal == cut_journal
    compare_marker_prefix(remount, accepted, indices, int(survived), "effect remount")
    same_effect_state(sync_cut, remount, "effect recovery sync cut")
    same_effect_state(event(recovered, "before"), sync_cut, "post-sync remount")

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
        "first_line_survived": survived,
        "source_watermark": last_source_sequence,
        "destination_sequences": sequences,
        "marker_indices": indices,
        "recovered_counts": [1, 1],
    }
