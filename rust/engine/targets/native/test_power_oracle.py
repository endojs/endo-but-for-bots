"""Exercise the qualification oracle with valid and inconsistent records."""

from copy import deepcopy
import hashlib
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from power_oracle import (
    PUBLICATION_CUTS,
    verify_publication_power,
    verify_checkpoint,
    verify_effects,
    verify_flushes,
    verify_initial_checkpoint,
    verify_published_fold,
    verify_partial_fold,
    verify_repair_writeback,
    verify_short_appends,
    verify_writeback,
)


NAMES = ["sync", "job", "nested"]
PREDECESSOR, SUCCESSOR, CLOSED = "1" * 32, "2" * 32, "3" * 32
STABLE_REF = hashlib.sha256(PREDECESSOR.encode()).hexdigest()
HEAPS = "/state/daemon/heaps"


def position(token=PREDECESSOR, cut=4, outbound=9, delivery=7, ref=STABLE_REF):
    return {"ref": ref, "token": token, "cut": cut,
            "outboundBase": outbound, "hubDelivery": str(delivery)}


def meta(checkpoint, **extra):
    return {**extra, "outboundBase": checkpoint["outboundBase"],
            "hubDelivery": checkpoint["hubDelivery"],
            "snapshot": {key: checkpoint[key] for key in ("ref", "token", "cut")}}


def digest(value):
    return hashlib.sha256(value.encode()).hexdigest()


def state(checkpoint, base, end, watermark=None, **fields):
    return {
        "meta": meta(checkpoint),
        "watermark": str(checkpoint["outboundBase"] if watermark is None else watermark),
        "journal": digest(f"owner-{base}-{end}"),
        "journalBase": base,
        "journalEnd": end,
        **fields,
    }


def action(**events):
    return {event: {"event": event, **deepcopy(record)} for event, record in events.items()}


def checkpoint_records(phase):
    predecessor = position()
    successor = position(SUCCESSOR, 5, 10, 8)
    baseline = state(predecessor, 4, 4)
    if phase in ("promotion-rename", "snapshot"):
        cut = state(successor, 4, 5)
        selected = cut
        resolved = None
    else:
        cut = state(predecessor, 4, 5, 10, meta=meta(predecessor, pendingSnapshot=successor))
        checkpoint = predecessor if phase == "checkpoint-intent" else successor
        selected = state(checkpoint, 4, 5, 10)
        resolved = action(before=cut, cut={**selected, "phase": "checkpoint-recovery"})
    done = state(position(CLOSED, 6, 12, 9), 6, 6)
    replay = 5 - selected["meta"]["snapshot"]["cut"]
    return (
        phase,
        action(done=baseline),
        action(before=baseline, cut={**cut, "phase": phase}),
        resolved,
        action(before=selected, ready={**selected, "replayedInputs": replay},
               done={**done, "count": "1"}),
        action(before=done, ready={**done, "replayedInputs": 0}, done={**done, "count": "1"}),
    )


def rename_undo_records():
    records = checkpoint_records("promotion-rename")
    cut = records[2]["cut"]
    before = {**cut, "meta": meta(position(), pendingSnapshot=position(SUCCESSOR, 5, 10, 8))}
    records[4]["before"] = {**before, "event": "before"}
    records[4]["ready"].update(journalBase=5, journal=digest("owner-5-5"))
    return records


def sqlite_records(phase):
    def op(role, name, offset=0, length=0, commit=False, **fields):
        return {"role": role, "op": name, "offset": offset, "length": length,
                "commit": commit, "armed": True, "rc": 0, **fields}

    fold = phase in ("first-fold", "published-fold")
    rows = [op("wal", "write", 32, 24, True), op("wal", "write", 56, 4096)]
    if phase not in ("wal-before-sync", "wal-released", "wal-inflight"):
        rows.append(op("wal", "sync", commit=True, flags=2))
    if fold:
        rows.extend([op("wal", "sync", flags=2), op("main", "fold-start"),
                     op("main", "write", 0, 4096)])
    rows.append(op("main" if fold else "wal", "cut", 0 if fold else 32,
                   4096 if fold else 4120, not fold, boundary=phase,
                   pid=42, frameOffset=32, pageSize=4096, databasePages=7, syncFlags=2))
    return rows


def wal_records(phase, selected="successor"):
    records = checkpoint_records(phase)
    records[2]["cut"].update(
        checkpointRequest={"heap": f"{HEAPS}/snapshots/{STABLE_REF}.sqlite",
                           "token": SUCCESSOR, "close": False},
        sqliteTrace=sqlite_records(phase), increments=[4],
    )
    if selected == "predecessor":
        for record in (records[3]["cut"], records[4]["before"], records[4]["ready"]):
            record["meta"] = meta(position())
        records[4]["ready"]["replayedInputs"] = 1
    records[3]["cut"]["ownerStart"] = {
        "token": PREDECESSOR if selected == "predecessor" else SUCCESSOR, "ref": STABLE_REF,
    }
    return records



NATIVE_SYNC = {"role": "wal", "op": "sync", "offset": 0, "length": 0,
               "commit": True, "armed": True, "rc": 0, "flags": 2}


def flush_records(inflight_selected="predecessor"):
    runs = {}
    for phase, selected, tag in (
        ("wal-released", "successor", "1234567890abcdef"),
        ("wal-inflight", inflight_selected, "fedcba0987654321"),
    ):
        _, *boots = wal_records(phase, selected)
        trial = dict(zip(("seed", "interrupted", "resolved", "recovered", "repeated"),
                         boots, strict=True))
        events = ["ready", "armed", "go", "held", "pending"]
        if phase == "wal-released":
            trial["interrupted"]["cut"]["nativeSync"] = dict(NATIVE_SYNC)
            events.append("released")
        events.extend(("cut", "killed"))
        trial["interrupted"].update(
            pending={"tag": tag, "sample": "raw kernel observation"},
            gate={"tag": tag, "events": events},
        )
        runs[phase] = trial
    return runs


def initial_records(phase, survived=False):
    owner_meta = {"debugLabel": "owner"}
    baseline = state(position(), 0, 4, 9, meta=owner_meta, increments=[], heapRefs=[])
    cut = state(position(), 0, 5, 10, meta=owner_meta, increments=[4], heapRefs=[])
    heap = f"{HEAPS}/incarnations/vat-owner-fixture/heap.sqlite"
    details = {"phase": phase,
               "checkpointRequest": {"heap": heap, "token": SUCCESSOR, "close": True}}
    if phase == "first-fold":
        details["sqliteTrace"] = sqlite_records(phase)
    else:
        orphan = digest(SUCCESSOR)
        details["rename"] = {"source": heap, "destination": f"{HEAPS}/snapshots/{orphan}.sqlite"}
        details["heapRefs"] = [orphan]
        if survived:
            cut["heapRefs"] = [orphan]
    ref = digest(CLOSED)
    done = state(position(CLOSED, 6, 12, 9, ref), 6, 6, count="1",
                 ownerStart={"ref": None, "token": PREDECESSOR}, heapRefs=[ref])
    repeat_done = {**done, "ownerStart": {"ref": ref, "token": CLOSED}}
    return (
        phase,
        action(done={**baseline, "count": "0"}),
        action(before=baseline, cut={**cut, **details}),
        action(before=cut, ready={**cut, "replayedInputs": cut["journalEnd"]}, done=done),
        action(before=done, ready={**done, "replayedInputs": 0}, done=repeat_done),
    )


def publication_records():
    trials = {}
    for phase in PUBLICATION_CUTS:
        _, seed, interrupted, recovered, repeated = initial_records("first-fold")
        mode = phase.split("-")[1]
        version = {"delete": 1, "wal": 2}[mode]
        common = {"role": "main", "armed": True, "rc": 0, "stage": f"before-{mode}"}
        rows = [{**common, "op": "write", "offset": 0, "length": 4096,
                 "writeVersion": version, "readVersion": version}]
        if "-after-" in phase:
            rows.append({**common, "op": "sync", "syncFlags": 2})
        rows.append({**common, "op": "cut", "boundary": phase, "pid": 31, "syncFlags": 2})
        interrupted["cut"].update(phase=phase, sqliteTrace=rows)
        trials[phase] = dict(seed=seed, interrupted=interrupted, recovered=recovered, repeated=repeated)
    return trials


class PublicationPowerTest(unittest.TestCase):
    def test_four_recoveries(self):
        records = publication_records()
        results = verify_publication_power(records)
        self.assertEqual(results.keys(), records.keys())
        for phase, result in results.items():
            self.assertEqual(result["sqlite_trace"], records[phase]["interrupted"]["cut"]["sqliteTrace"])
            self.assertEqual(result["replayed_inputs"], [5, 0])

    def test_require_all_cuts_and_same_seed(self):
        records = publication_records()
        records[PUBLICATION_CUTS[-1]]["seed"]["done"]["count"] = "00"
        with self.assertRaisesRegex(ValueError, "share one unpublished seed"):
            verify_publication_power(records)
        del records[PUBLICATION_CUTS[-1]]
        with self.assertRaisesRegex(ValueError, "all four"):
            verify_publication_power(records)

    def test_exact_sqlite_operations(self):
        for phase in PUBLICATION_CUTS:
            for index, field, value in (
                (0, "stage", "after-delete"), (0, "readVersion", False),
                (0, "offset", False), (0, "length", 2048), (0, "armed", 1),
                (0, "role", "wal"), (0, "rc", 10), (0, "extra", 0),
                (-1, "boundary", "first-fold"), (-1, "pid", True), (-1, "syncFlags", 0),
            ):
                with self.subTest(phase=phase, index=index, field=field):
                    records = publication_records()
                    records[phase]["interrupted"]["cut"]["sqliteTrace"][index][field] = value
                    with self.assertRaisesRegex(ValueError, "publication"):
                        verify_publication_power(records)
            records = publication_records()
            rows = records[phase]["interrupted"]["cut"]["sqliteTrace"]
            if "-after-" in phase:
                rows[1]["syncFlags"] = 3
                with self.assertRaisesRegex(ValueError, "SQLite witness"):
                    verify_publication_power(records)
                del rows[1]
            else:
                rows.insert(1, dict(rows[0], op="sync"))
            with self.assertRaisesRegex(ValueError, "trace length"):
                verify_publication_power(records)

    def test_retention_fresh_heap_and_replay(self):
        phase = PUBLICATION_CUTS[0]
        for boot, event_name, key, value in (
            ("interrupted", "cut", "journalBase", 1), ("recovered", "before", "journal", digest("other")),
            ("interrupted", "cut", "heapRefs", [digest(SUCCESSOR)]),
            ("recovered", "done", "ownerStart", {"ref": None, "token": SUCCESSOR}),
            ("recovered", "ready", "replayedInputs", 4), ("repeated", "ready", "replayedInputs", 1),
        ):
            with self.subTest(boot=boot, event=event_name, key=key):
                records = publication_records()
                records[phase][boot][event_name][key] = value
                with self.assertRaises(ValueError):
                    verify_publication_power(records)


def published_fold_records():
    phase = "published-fold"
    predecessor = state(position(), 4, 4, increments=[])
    successor = state(position(SUCCESSOR, 6, 10, 8), 6, 6, increments=[])
    closed = state(position(CLOSED, 7, 12, 9), 7, 7, increments=[])
    before_trim = {"journalBase": 4, "journalEnd": 6,
                   "journal": digest("owner-4-6"), "increments": [5]}
    request = {"heap": f"{HEAPS}/snapshots/{STABLE_REF}.sqlite",
               "token": SUCCESSOR, "close": False}
    return (
        action(done={**predecessor, "count": "0"}),
        action(before=predecessor, cut={
            **successor, "phase": phase, "beforeTrim": before_trim,
            "checkpointRequest": request, "sqliteTrace": sqlite_records(phase),
            "ownerStart": {"ref": STABLE_REF, "token": PREDECESSOR},
        }),
        action(before=successor, ready={**successor, "replayedInputs": 0},
               done={**closed, "count": "1",
                     "ownerStart": {"ref": STABLE_REF, "token": SUCCESSOR}}),
        action(before=closed, ready={**closed, "replayedInputs": 0},
               done={**closed, "count": "1",
                     "ownerStart": {"ref": STABLE_REF, "token": CLOSED}}),
    )


def partial_fold_records():
    records = published_fold_records()
    cut = records[1]["cut"]
    trace = cut["sqliteTrace"]
    size = 4096
    split = 1536
    frame = 32 + 2 * (size + 24)
    trace[0]["offset"], trace[1]["offset"] = frame, frame + 24
    cut["phase"] = trace[-1]["boundary"] = "published-partial-fold"
    trace[-1].update(frameOffset=frame, offset=size, length=split)
    full = trace[-2]
    trace[-1:-1] = [{**full, "offset": size, "length": split},
                    {**full, "op": "prefix-sync", "offset": 0, "length": 0, "flags": 3}]
    old, target = bytes(size), bytes([255]) * size
    raw = {"heap": cut["checkpointRequest"]["heap"], "pageSize": size, "offset": size,
           "mainSha256": hashlib.sha256(target[:split] + old[split:]).hexdigest(),
           "walSha256": digest("committed wal")}
    cut["partialPage"] = {**raw, "oldHex": old.hex(), "targetHex": target.hex(),
                          "frameOffset": frame, "frames": [2, 1, 2]}
    records[2]["before"]["partialPage"] = raw
    return records


class PartialFoldTest(unittest.TestCase):
    def test_partial_fold_requires_a_sector_boundary_beyond_the_header(self):
        for offset, length in ((0, 512), (4096, 95)):
            with self.subTest(offset=offset, length=length):
                records = partial_fold_records()
                trace = records[1]["cut"]["sqliteTrace"]
                for row in (trace[-1], trace[-3]):
                    row.update(offset=offset, length=length)
                with self.assertRaisesRegex(ValueError, "whole-sector prefix"):
                    verify_partial_fold(*records)

    def test_verifies_mixed_page(self):
        records = partial_fold_records()
        result = verify_partial_fold(*records)
        self.assertEqual(result["partial_page"]["split"], 1536)
        self.assertEqual(result["replayed_inputs"], [0, 0])

    def test_rejects_inconsistent_evidence(self):
        for change in ("old", "target", "unchanged-prefix", "unchanged-suffix", "offset",
                       "remount-offset", "frame", "frames", "wal", "missing", "heap",
                       "failed-sync", "sqlite-sync", "sync-flags", "repeat-write",
                       "zero-prefix", "full-prefix"):
            with self.subTest(change=change):
                records = partial_fold_records()
                cut, before = records[1]["cut"], records[2]["before"]
                page, remount = cut["partialPage"], before["partialPage"]
                trace = cut["sqliteTrace"]
                if change in ("old", "target"):
                    raw = bytes.fromhex(page[change + "Hex"])
                    page["mainSha256"] = remount["mainSha256"] = hashlib.sha256(raw).hexdigest()
                elif change in ("unchanged-prefix", "unchanged-suffix"):
                    split = trace[-1]["length"] * 2
                    old, target = page["oldHex"], page["targetHex"]
                    page["targetHex"] = (old[:split] + target[split:] if change == "unchanged-prefix"
                                         else target[:split] + old[split:])
                elif change == "offset":
                    page["offset"] = remount["offset"] = 0
                elif change == "remount-offset":
                    remount["offset"] = 0
                elif change == "frame":
                    page["frameOffset"] = 32
                elif change == "frames":
                    page["frames"].pop()
                elif change == "wal":
                    remount["walSha256"] = digest("different wal")
                elif change == "missing":
                    del before["partialPage"]
                elif change == "heap":
                    page["heap"] = remount["heap"] = "/other.sqlite"
                elif change == "failed-sync":
                    trace[-2]["rc"] = 10
                elif change == "sqlite-sync":
                    trace[-2]["op"] = "sync"
                elif change == "sync-flags":
                    trace[-2]["flags"] = 2
                elif change == "repeat-write":
                    trace[-4]["offset"] = page["offset"]
                else:
                    trace[-1]["length"] = trace[-3]["length"] = (
                        0 if change == "zero-prefix" else page["pageSize"])
                with self.assertRaises(ValueError):
                    verify_partial_fold(*records)


def effects_records(survives=True):
    predecessor = position()
    recorder = position(cut=3, outbound=5, delivery=14)
    markers = [{"b64": b64, "hubSequence": str(i)}
               for i, b64 in enumerate(("c3luYw==", "am9i", "bmVzdGVk"), 15)]
    indices = [3, 4, 5]
    source = "aW5wdXQ="
    observations = [
        {"event": "dispatch", "workerId": "source", "b64": source},
        {"event": "batch", "workerId": "source",
         "frames": [{"b64": row["b64"], "sequenceNumber": i}
                    for i, row in enumerate(markers, 10)]},
    ]
    baseline = state(
        predecessor, 4, 4,
        recorderMeta=meta(recorder), recorderDelivery="14",
        recorderJournal=digest("recorder-seed"), recorderJournalBase=3, recorderJournalEnd=3,
        recorderHeader=digest("recorder-seed"),
        queue=[], markers=[], markerIndices=[], sourceInput=None, sourceEvents=[],
    )
    ready = {
        **baseline, **state(predecessor, 4, 5, 12),
        "recorderDelivery": "17", "recorderJournal": digest("recorder-recovered"),
        "recorderJournalEnd": 6, "markers": markers, "markerIndices": indices,
        "sourceInput": source, "sourceEvents": observations,
    }
    cut = {
        **ready, "phase": "failed-destination-append",
        "queue": [markers[0], {"b64": markers[1]["b64"]},
                  {"b64": markers[2]["b64"], "hubSequence": ""}],
        "recorderDelivery": "15", "recorderJournal": digest("recorder-append"),
        "recorderJournalEnd": 4, "markers": markers[:1], "markerIndices": indices[:1],
    }
    remount = cut.copy()
    del remount["phase"]
    remount["sourceEvents"] = []
    if not survives:
        remount.update(recorderJournal=baseline["recorderJournal"], recorderJournalEnd=3,
                       markers=[], markerIndices=[])
    done = {
        **baseline, **state(position(CLOSED, 7, 14, 8), 7, 7),
        "recorderMeta": meta(position(CLOSED, 7, 7, 18)), "recorderDelivery": "18",
        "recorderJournal": digest("recorder-closed"), "recorderJournalBase": 7,
        "recorderJournalEnd": 7, "recorderHeader": digest("recorder-closed"),
        "count": "1", "names": NAMES,
    }
    return (
        action(done=baseline),
        action(before=baseline, ready=ready, done=done),
        action(before=baseline, cut=cut),
        action(before=remount, ready=ready, done=done),
        action(before=done, ready=done, done=done),
        action(before=remount, cut={**remount, "phase": "effect-recovery-sync"}),
    )


def check_effects(*records):
    return verify_effects(*records[:5], sync=records[5])


class CheckpointOracleTest(unittest.TestCase):
    def test_both_pending_choices_and_promoted_snapshot(self):
        for phase, selected in (("checkpoint-intent", "predecessor"),
                                ("checkpoint-commit", "successor"), ("snapshot", "successor")):
            with self.subTest(phase=phase):
                result = verify_checkpoint(*checkpoint_records(phase))
                self.assertEqual(result["selected"], selected)

    def test_published_fold_recovers_exact_token_after_trimming(self):
        result = verify_published_fold(*published_fold_records())
        self.assertEqual(result["selected"], "successor")
        self.assertEqual(result["increment_index"], 5)
        self.assertEqual(result["recovery_start"]["token"], SUCCESSOR)
        self.assertEqual(result["restart_start"]["token"], CLOSED)
        self.assertEqual(result["replayed_inputs"], [0, 0])

    def test_published_fold_rejects_inconsistent_cut(self):
        for path, value, message in (
            (("meta", "pendingSnapshot"), position(), "pending checkpoint"),
            (("journalBase",), 4, "journal suffix"),
            (("watermark",), "9", "watermark mismatch"),
            (("meta", "hubDelivery"), "7", "replay position mismatch"),
            (("checkpointRequest", "close"), True, "checkpoint request"),
            (("checkpointRequest", "token"), PREDECESSOR, "checkpoint request"),
            (("checkpointRequest", "heap"), "/unrelated.sqlite", "checkpoint request"),
            (("ownerStart", "token"), SUCCESSOR, "owner startup token"),
            (("beforeTrim", "journalBase"), 5, "pre-trim journal"),
            (("beforeTrim", "journalEnd"), 7, "pre-trim journal"),
            (("beforeTrim", "increments"), [4, 5], "exactly one journal increment"),
            (("beforeTrim", "increments"), [6], "increment outside"),
        ):
            with self.subTest(path=path, value=value):
                records = published_fold_records()
                target = records[1]["cut"]
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_published_fold(*records)

    def test_published_fold_rejects_wrong_sqlite_operation_order(self):
        for index, message in ((2, "commit sync"), (3, "fold WAL sync"),
                               (4, "first main page write")):
            with self.subTest(index=index):
                records = published_fold_records()
                del records[1]["cut"]["sqliteTrace"][index]
                with self.assertRaisesRegex(ValueError, message):
                    verify_published_fold(*records)
        records = published_fold_records()
        trace = records[1]["cut"]["sqliteTrace"]
        trace.insert(-1, {**trace[-2], "op": "sync"})
        with self.assertRaisesRegex(ValueError, "first main page write"):
            verify_published_fold(*records)

    def test_published_fold_rejects_changed_remount_or_recovered_owner(self):
        for boot, stage, field, value, message in (
            (2, "before", "meta", meta(position()), "owner metadata changed"),
            (2, "before", "journal", digest("wrong journal"), "owner journal changed"),
            (2, "before", "watermark", "9", "owner watermark changed"),
            (2, "ready", "replayedInputs", 1, "expected 0 replayed inputs"),
            (2, "done", "ownerStart", None, "owner startup reference"),
            (2, "done", "ownerStart", {"ref": STABLE_REF, "token": PREDECESSOR},
             "owner startup token"),
            (3, "ready", "ownerStart", {"ref": STABLE_REF, "token": SUCCESSOR},
             "owner startup token"),
            (3, "ready", "replayedInputs", 1, "expected 0 replayed inputs"),
            (3, "done", "count", "2", "restart count is not one"),
        ):
            with self.subTest(boot=boot, stage=stage, field=field):
                records = published_fold_records()
                records[boot][stage][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_published_fold(*records)

    def test_rename_can_survive_or_leave_its_intent(self):
        for records, survived in ((checkpoint_records("promotion-rename"), True),
                                  (rename_undo_records(), False)):
            with self.subTest(survived=survived):
                result = verify_checkpoint(*records)
                self.assertEqual(result["selected"], "successor")
                self.assertEqual(result["promotion_survived"], survived)

    def test_reject_rename_remount_with_inconsistent_intent(self):
        for field, value in (("token", CLOSED), ("ref", "other.sqlite"), ("cut", 6),
                             ("outboundBase", 9), ("hubDelivery", "7")):
            with self.subTest(field=field):
                records = rename_undo_records()
                records[4]["before"]["meta"]["pendingSnapshot"][field] = value
                with self.assertRaisesRegex(ValueError, "exact pending successor"):
                    verify_checkpoint(*records)

    def test_rename_remount_requires_untrimmed_journal(self):
        records = rename_undo_records()
        records[4]["before"]["journalBase"] = 5
        with self.assertRaisesRegex(ValueError, "promotion remount changed the unpruned journal"):
            verify_checkpoint(*records)

    def test_rename_recovery_cannot_select_predecessor(self):
        records = rename_undo_records()
        records[4]["ready"]["meta"] = meta(position())
        with self.assertRaisesRegex(ValueError, "checkpoint recovery: wrong published checkpoint"):
            verify_checkpoint(*records)

    def test_missing_resolution_boundary(self):
        records = list(checkpoint_records("checkpoint-intent"))
        records[3] = None
        with self.assertRaisesRegex(ValueError, "missing second interruption"):
            verify_checkpoint(*records)

    def test_inconsistent_selection_metadata(self):
        for key, bad in (("outboundBase", 9), ("hubDelivery", "7")):
            with self.subTest(field=key):
                records = checkpoint_records("checkpoint-commit")
                records[3]["cut"]["meta"][key] = bad
                with self.assertRaisesRegex(ValueError, "wrong published checkpoint"):
                    verify_checkpoint(*records)

    def test_lost_intent(self):
        records = checkpoint_records("checkpoint-commit")
        del records[3]["before"]["meta"]["pendingSnapshot"]
        with self.assertRaisesRegex(ValueError, "first remount: owner metadata changed"):
            verify_checkpoint(*records)

    def test_pruning_during_resolution(self):
        records = checkpoint_records("checkpoint-intent")
        records[3]["cut"]["journal"] = digest("pruned")
        with self.assertRaisesRegex(ValueError, "changed the unpruned journal"):
            verify_checkpoint(*records)

    def test_snapshot_cut_already_pruned(self):
        records = checkpoint_records("snapshot")
        records[2]["cut"]["journalBase"] = 5
        with self.assertRaisesRegex(ValueError, "lacks the unpruned suffix"):
            verify_checkpoint(*records)

    def test_repeated_checkpoint_replay(self):
        records = checkpoint_records("checkpoint-intent")
        records[5]["done"]["count"] = "2"
        with self.assertRaisesRegex(ValueError, "ordinary restart count"):
            verify_checkpoint(*records)

    def test_recovery_replays_exactly_the_suffix_and_ordinary_startup_replays_nothing(self):
        records = checkpoint_records("checkpoint-intent")
        self.assertEqual(verify_checkpoint(*records)["replayed_inputs"], [1, 0])
        for stage, replay in ((4, 0), (4, "1"), (5, 1), (5, False)):
            with self.subTest(stage=stage, replay=replay):
                records = checkpoint_records("checkpoint-intent")
                records[stage]["ready"]["replayedInputs"] = replay
                with self.assertRaisesRegex(ValueError, "expected .* replayed inputs"):
                    verify_checkpoint(*records)


class SqliteCutOracleTest(unittest.TestCase):
    def test_native_wal_sync_choices(self):
        for phase, selected in (("wal-before-sync", "predecessor"),
                                ("wal-before-sync", "successor"),
                                ("wal-after-sync", "successor")):
            with self.subTest(phase=phase, selected=selected):
                result = verify_checkpoint(*wal_records(phase, selected))
                self.assertEqual(result["selected"], selected)
                self.assertEqual(result["sqlite_trace"][-1]["boundary"], phase)

    def test_after_native_sync_cannot_select_predecessor(self):
        records = wal_records("wal-after-sync", "predecessor")
        with self.assertRaisesRegex(ValueError, "wrong published checkpoint"):
            verify_checkpoint(*records)

    def test_wal_cut_must_target_the_pending_heap_and_token(self):
        for field, value in (("token", PREDECESSOR), ("heap", "/unrelated.sqlite"), ("close", True)):
            with self.subTest(field=field):
                records = wal_records("wal-before-sync")
                records[2]["cut"]["checkpointRequest"][field] = value
                with self.assertRaisesRegex(ValueError, "checkpoint request"):
                    verify_checkpoint(*records)

    def test_wal_cut_requires_complete_commit_payload(self):
        records = wal_records("wal-after-sync")
        records[2]["cut"]["sqliteTrace"][1]["length"] = 4095
        with self.assertRaisesRegex(ValueError, "missing complete commit frame payload"):
            verify_checkpoint(*records)

    def test_unrelated_sync_cannot_split_the_selected_payload(self):
        records = wal_records("wal-after-sync")
        trace = records[2]["cut"]["sqliteTrace"]
        trace.insert(1, {**trace[2], "commit": False})
        with self.assertRaisesRegex(ValueError, "missing complete commit frame payload"):
            verify_checkpoint(*records)

    def test_wal_payload_cannot_have_a_gap_overlap_or_oversized_write(self):
        for offset, length in ((57, 4095), (55, 4097), (56, 4097)):
            with self.subTest(offset=offset, length=length):
                records = wal_records("wal-after-sync")
                records[2]["cut"]["sqliteTrace"][1].update(offset=offset, length=length)
                with self.assertRaisesRegex(ValueError, "noncontiguous or oversized commit frame"):
                    verify_checkpoint(*records)

    def test_sync_can_follow_the_partial_payload_of_a_padding_frame(self):
        records = wal_records("wal-after-sync")
        trace = records[2]["cut"]["sqliteTrace"]
        trace[2:2] = [{**trace[0], "offset": 4152},
                      {**trace[1], "offset": 4176, "length": 1024}]
        self.assertEqual(verify_checkpoint(*records)["selected"], "successor")

    def test_later_wal_write_cannot_overlap_the_selected_frame(self):
        for phase in ("wal-before-sync", "wal-after-sync", "first-fold"):
            for offset in (31, 32, 56, 4151):
                with self.subTest(phase=phase, offset=offset):
                    if phase == "first-fold":
                        records = initial_records(phase)
                        verify = verify_initial_checkpoint
                    else:
                        records = wal_records(phase)
                        verify = verify_checkpoint
                    trace = records[2]["cut"]["sqliteTrace"]
                    trace.insert(2, {**trace[0], "offset": offset, "commit": False})
                    with self.assertRaisesRegex(ValueError, "overlaps the selected commit frame"):
                        verify(*records)

    def test_sync_must_match_requested_side(self):
        for phase, other in (("wal-before-sync", "wal-after-sync"),
                             ("wal-after-sync", "wal-before-sync")):
            with self.subTest(phase=phase):
                records = wal_records(phase)
                trace = sqlite_records(other)
                trace[-1]["boundary"] = phase
                records[2]["cut"]["sqliteTrace"] = trace
                with self.assertRaisesRegex(ValueError, "pre-sync cut|missing native commit sync"):
                    verify_checkpoint(*records)

    def test_wal_resolution_must_match_observed_native_token(self):
        records = wal_records("wal-before-sync")
        records[3]["cut"]["ownerStart"]["token"] = PREDECESSOR
        with self.assertRaisesRegex(ValueError, "wrong owner startup token"):
            verify_checkpoint(*records)

    def test_wal_successor_must_cover_the_increment(self):
        records = wal_records("wal-before-sync")
        records[2]["cut"]["increments"] = [5]
        with self.assertRaisesRegex(ValueError, "increment outside the checkpoint input range"):
            verify_checkpoint(*records)



class FlushOracleTest(unittest.TestCase):
    def setUp(self):
        self.pending = Mock(side_effect=lambda record, _: {"tag": record["tag"], "matched": True})
        self.enterContext(patch.dict("sys.modules", {
            "flush_witness": SimpleNamespace(verify_pending=self.pending),
        }))

    def test_flush_trials_verify_released_and_both_inflight_choices(self):
        for selected, replays in (("predecessor", [1, 0]), ("successor", [0, 0])):
            with self.subTest(selected=selected):
                records = flush_records(selected)
                results = verify_flushes(records)
                self.assertEqual(results["wal-released"]["selected"], "successor")
                self.assertEqual(results["wal-released"]["native_sync"], NATIVE_SYNC)
                self.assertEqual(results["wal-released"]["replayed_inputs"], [0, 0])
                self.assertEqual(results["wal-inflight"]["selected"], selected)
                self.assertEqual(results["wal-inflight"]["replayed_inputs"], replays)
                self.assertNotIn("native_sync", results["wal-inflight"])
                for phase, result in results.items():
                    interrupted = records[phase]["interrupted"]
                    self.assertEqual(result["gate"], interrupted["gate"])
                    self.assertEqual(result["pending"], {"tag": interrupted["gate"]["tag"], "matched": True})
                    self.pending.assert_any_call(interrupted["pending"], interrupted["cut"])
        self.assertEqual(self.pending.call_count, 4)

    def test_flush_trials_require_same_seed_and_distinct_tags(self):
        records = flush_records()
        records["wal-inflight"]["seed"]["done"]["watermark"] = "99"
        with self.assertRaisesRegex(ValueError, "must share one closed seed"):
            verify_flushes(records)

        records = flush_records()
        interrupted = records["wal-inflight"]["interrupted"]
        tag = records["wal-released"]["interrupted"]["gate"]["tag"]
        interrupted["gate"]["tag"] = tag
        interrupted["pending"]["tag"] = tag
        with self.assertRaisesRegex(ValueError, "must use distinct tags"):
            verify_flushes(records)

    def test_flush_gate_rejects_wrong_tag_or_order(self):
        for phase, change, message in (
            ("wal-released", {"tag": "1234567890ABCDEF"}, "invalid WAL flush trial tag"),
            ("wal-inflight", {"tag": "1234"}, "invalid WAL flush trial tag"),
            ("wal-released", {"events": ["ready", "armed", "held", "go", "pending", "released", "cut", "killed"]},
             "wrong WAL flush gate event order"),
            ("wal-released", {"events": ["ready", "armed", "go", "held", "pending", "cut", "killed"]},
             "wrong WAL flush gate event order"),
            ("wal-inflight", {"events": ["ready", "armed", "go", "held", "pending", "released", "cut", "killed"]},
             "wrong WAL flush gate event order"),
        ):
            with self.subTest(phase=phase, change=change):
                records = flush_records()
                records[phase]["interrupted"]["gate"].update(change)
                with self.assertRaisesRegex(ValueError, message):
                    verify_flushes(records)

    def test_flush_pending_tag_and_kernel_verdict_are_required(self):
        records = flush_records()
        records["wal-inflight"]["interrupted"]["pending"]["tag"] = "0000000000000000"
        with self.assertRaisesRegex(ValueError, "pending WAL flush witness does not match the gate tag"):
            verify_flushes(records)
        self.pending.side_effect = ValueError("kernel witness rejected")
        with self.assertRaisesRegex(ValueError, "kernel witness rejected"):
            verify_flushes(flush_records())

    def test_flush_trials_keep_the_native_trace_before_sync(self):
        for phase in ("wal-released", "wal-inflight"):
            with self.subTest(phase=phase):
                records = flush_records()
                trace = records[phase]["interrupted"]["cut"]["sqliteTrace"]
                trace.insert(-1, dict(NATIVE_SYNC))
                with self.assertRaisesRegex(ValueError, "work advanced beyond the pre-sync cut"):
                    verify_flushes(records)

        records = flush_records()
        records["wal-inflight"]["interrupted"]["cut"]["sqliteTrace"][-1]["boundary"] = "wal-before-sync"
        with self.assertRaisesRegex(ValueError, "wrong SQLite cut witness"):
            verify_flushes(records)

    def test_flush_released_control_requires_a_matching_successful_native_sync(self):
        for field, value, message in (
            ("role", "main", "missing successful released native WAL sync"),
            ("op", "write", "missing successful released native WAL sync"),
            ("offset", 1, "missing successful released native WAL sync"),
            ("length", 1, "missing successful released native WAL sync"),
            ("commit", False, "missing successful released native WAL sync"),
            ("armed", False, "missing successful released native WAL sync"),
            ("rc", False, "missing successful released native WAL sync"),
            ("rc", 1, "missing successful released native WAL sync"),
            ("flags", 3, "flags do not match"),
        ):
            with self.subTest(field=field, value=value):
                records = flush_records()
                records["wal-released"]["interrupted"]["cut"]["nativeSync"][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_flushes(records)

        records = flush_records()
        del records["wal-released"]["interrupted"]["cut"]["nativeSync"]
        with self.assertRaisesRegex(ValueError, "missing successful released native WAL sync"):
            verify_flushes(records)

    def test_flush_inflight_trial_cannot_report_native_sync_completion(self):
        records = flush_records()
        records["wal-inflight"]["interrupted"]["cut"]["nativeSync"] = dict(NATIVE_SYNC)
        with self.assertRaisesRegex(ValueError, "in-flight WAL sync reported completion"):
            verify_flushes(records)

    def test_flush_released_control_requires_the_successor_without_replay(self):
        records = flush_records()
        records["wal-released"]["resolved"]["cut"]["meta"] = meta(position())
        with self.assertRaisesRegex(ValueError, "resolution boundary: wrong published checkpoint"):
            verify_flushes(records)

        records = flush_records()
        released = records["wal-released"]
        for record in (released["interrupted"]["cut"], *released["resolved"].values()):
            record["journalEnd"] += 1
        with self.assertRaisesRegex(ValueError, "released WAL checkpoint has a replay suffix"):
            verify_flushes(records)

    def test_flush_inflight_trial_requires_a_matching_recovery_record_and_replay(self):
        records = flush_records()
        records["wal-inflight"]["resolved"]["cut"]["ownerStart"]["token"] = SUCCESSOR
        with self.assertRaisesRegex(ValueError, "checkpoint recovery: wrong owner startup token"):
            verify_flushes(records)

        records = flush_records()
        records["wal-inflight"]["recovered"]["ready"]["replayedInputs"] = 0
        with self.assertRaisesRegex(ValueError, "expected 1 replayed inputs"):
            verify_flushes(records)


class InitialCheckpointOracleTest(unittest.TestCase):
    def test_first_checkpoint_from_journal(self):
        for phase, survived in (("first-fold", False), ("first-rename", False), ("first-rename", True)):
            with self.subTest(phase=phase, survived=survived):
                result = verify_initial_checkpoint(*initial_records(phase, survived))
                self.assertEqual(result["checkpoint"]["token"], CLOSED)
                self.assertIsNone(result["recovery_start"]["ref"])
                self.assertEqual(result.get("orphan_survived", False), survived)
                self.assertEqual(result["replayed_inputs"], [5, 0])

    def test_first_recovery_must_replay_the_complete_journal(self):
        records = initial_records("first-fold")
        records[3]["ready"]["replayedInputs"] = 4
        with self.assertRaisesRegex(ValueError, "recovery: expected 5 replayed inputs"):
            verify_initial_checkpoint(*records)

    def test_first_fold_requires_fold_sync_and_only_one_main_write(self):
        for operation in ("sync", "extra write"):
            with self.subTest(operation=operation):
                records = initial_records("first-fold")
                trace = records[2]["cut"]["sqliteTrace"]
                if operation == "sync":
                    del trace[3]
                else:
                    trace.insert(-1, deepcopy(trace[-2]))
                with self.assertRaisesRegex(ValueError, "fold WAL sync|first main page write"):
                    verify_initial_checkpoint(*records)

    def test_first_checkpoint_requires_full_journal_and_no_intent_or_publication(self):
        for field in ("snapshot", "pendingSnapshot", "journalBase"):
            with self.subTest(field=field):
                records = initial_records("first-fold")
                if field == "journalBase":
                    records[2]["cut"][field] = 1
                else:
                    records[2]["cut"]["meta"][field] = position()
                with self.assertRaisesRegex(ValueError, "unexpected checkpoint|lacks the full journal"):
                    verify_initial_checkpoint(*records)

    def test_first_remount_must_preserve_journal_and_watermark(self):
        for field, value in (("journal", digest("changed bytes")), ("watermark", "9")):
            with self.subTest(field=field):
                records = initial_records("first-fold")
                records[3]["before"][field] = value
                with self.assertRaisesRegex(ValueError, "first checkpoint remount: owner .* changed"):
                    verify_initial_checkpoint(*records)

    def test_first_recovery_requires_one_increment_and_new_heap(self):
        records = initial_records("first-rename", True)
        records[2]["cut"]["increments"].append(5)
        with self.assertRaisesRegex(ValueError, "exactly one journal increment"):
            verify_initial_checkpoint(*records)
        records = initial_records("first-rename", True)
        records[3]["done"]["ownerStart"]["ref"] = digest(SUCCESSOR)
        with self.assertRaisesRegex(ValueError, "wrong owner startup reference"):
            verify_initial_checkpoint(*records)

    def test_first_recovery_cannot_publish_orphan_reference(self):
        records = initial_records("first-rename", True)
        orphan = digest(SUCCESSOR)
        for record in (records[3]["done"], *records[4].values()):
            record["meta"]["snapshot"]["ref"] = orphan
            record["heapRefs"] = [orphan]
        records[4]["done"]["ownerStart"]["ref"] = orphan
        with self.assertRaisesRegex(ValueError, "reused an unpublished heap"):
            verify_initial_checkpoint(*records)

    def test_first_recovery_must_resume_published_heap_on_repeat(self):
        records = initial_records("first-fold")
        records[4]["done"]["ownerStart"]["ref"] = None
        with self.assertRaisesRegex(ValueError, "ordinary restart: wrong owner startup reference"):
            verify_initial_checkpoint(*records)


class EffectOracleTest(unittest.TestCase):
    def test_first_line_can_survive_or_be_lost(self):
        for survived in (True, False):
            with self.subTest(survived=survived):
                result = check_effects(*effects_records(survived))
                self.assertEqual(result["first_line_survived"], survived)
                self.assertEqual(result["destination_sequences"], [15, 16, 17])

    def test_last_accepted_marker_can_remain_queued(self):
        records = effects_records()
        for stage in (records[1]["ready"], records[3]["ready"]):
            stage["queue"] = stage["markers"][-1:]
        self.assertEqual(check_effects(*records)["destination_sequences"], [15, 16, 17])

    def test_queue_can_only_retain_the_last_accepted_marker(self):
        for selector in (slice(None, 1), slice(1, None)):
            with self.subTest(selector=selector):
                records = effects_records()
                ready = records[1]["ready"]
                ready["queue"] = ready["markers"][selector]
                with self.assertRaisesRegex(ValueError, "other than the last accepted marker"):
                    check_effects(*records)

    def test_missing_queue_tail(self):
        records = effects_records()
        records[2]["cut"]["queue"].pop()
        with self.assertRaisesRegex(ValueError, "wrong queued marker batch"):
            check_effects(*records)

    def test_reassigned_queue_head(self):
        records = effects_records()
        records[5]["before"]["queue"][0]["hubSequence"] = "25"
        with self.assertRaisesRegex(ValueError, "wrong destination queue head"):
            check_effects(*records)

    def test_wrong_accepted_sequence_or_bytes(self):
        for key, bad in (("hubSequence", "22"), ("b64", "aW5qZWN0ZWQ=")):
            with self.subTest(field=key):
                records = effects_records()
                records[3]["ready"]["markers"][1][key] = bad
                with self.assertRaisesRegex(ValueError, "wrong destination marker bytes or sequences"):
                    check_effects(*records)

    def test_marker_written_at_wrong_absolute_index(self):
        records = effects_records()
        records[3]["ready"]["recorderJournalEnd"] = 7
        records[3]["ready"]["markerIndices"] = [3, 4, 6]
        with self.assertRaisesRegex(ValueError, "wrong marker positions"):
            check_effects(*records)

    def test_lost_source_watermark(self):
        records = effects_records()
        records[5]["before"]["watermark"] = "9"
        with self.assertRaisesRegex(ValueError, "wrong source watermark"):
            check_effects(*records)

    def test_new_append_after_ordinary_restart(self):
        records = effects_records()
        records[4]["ready"]["recorderJournal"] = digest("unexpected append")
        with self.assertRaisesRegex(ValueError, "recorder journal changed"):
            check_effects(*records)

    def test_remount_must_not_contain_an_extra_unmarked_record(self):
        records = effects_records()
        records[5]["before"]["recorderJournalEnd"] += 1
        with self.assertRaisesRegex(ValueError, "only the first complete marker line"):
            check_effects(*records)

    def test_remount_must_preserve_the_header(self):
        records = effects_records(False)
        records[5]["before"]["recorderHeader"] = digest("changed header")
        with self.assertRaisesRegex(ValueError, "only the first complete marker line"):
            check_effects(*records)

    def test_sync_cut_must_preserve_the_recorder_journal(self):
        records = effects_records()
        records[5]["cut"]["recorderJournal"] = digest("unexpected append at sync")
        with self.assertRaisesRegex(ValueError, "sync cut: recorder journal changed"):
            check_effects(*records)

    def test_post_sync_remount_must_preserve_queue(self):
        records = effects_records()
        records[3]["before"]["queue"].pop()
        with self.assertRaisesRegex(ValueError, "post-sync remount: queue changed"):
            check_effects(*records)

    def test_replay_batch_bytes_must_match_the_control(self):
        records = effects_records()
        records[3]["ready"]["sourceEvents"][1]["frames"][0]["b64"] = "b3RoZXI="
        with self.assertRaisesRegex(ValueError, "source input or numbered batch changed"):
            check_effects(*records)

    def test_source_input_must_match_its_dispatch(self):
        records = effects_records()
        records[2]["cut"]["sourceInput"] = "b3RoZXI="
        with self.assertRaisesRegex(ValueError, "source dispatch does not match"):
            check_effects(*records)

    def test_ordinary_restart_must_not_replay_source_batch(self):
        records = effects_records()
        records[4]["ready"]["sourceEvents"] = records[3]["ready"]["sourceEvents"]
        with self.assertRaisesRegex(ValueError, "ordinary restart replayed source events"):
            check_effects(*records)

    def test_repeated_guest_marker(self):
        records = effects_records()
        records[4]["done"]["names"].append("nested")
        with self.assertRaisesRegex(ValueError, "wrong guest marker order or count"):
            check_effects(*records)



def writeback_records(orphan_survives=True, line_survives=True):
    rename_phase, *rename_boots = initial_records("first-rename", survived=orphan_survives)
    rename = dict(zip(("seed", "interrupted", "recovered", "repeated"), rename_boots, strict=True))
    ref = digest(SUCCESSOR)
    digests = {ref: digest("unpublished heap bytes")}
    rename["interrupted"]["cut"]["heapDigests"] = dict(digests)
    rename["recovered"]["before"]["heapDigests"] = dict(digests) if orphan_survives else {}

    append_phase = "failed-destination-append"
    append = dict(zip(("seed", "control", "interrupted", "recovered", "repeated", "sync"),
                      effects_records(line_survives), strict=True))
    for boot in append.values():
        for record in boot.values():
            record["recorderTerminated"] = True

    witness = {"elapsedMs": 45_000, "dirtyExpireCentisecs": 3000,
               "dirtyWritebackCentisecs": 500, "stoppedBefore": True, "stoppedAfter": True}
    for run in (rename, append):
        run["interrupted"]["cut"]["writeback"] = dict(witness)

    return {rename_phase: rename, append_phase: append}


class WritebackOracleTest(unittest.TestCase):
    def test_writeback_verifies_both_survivors(self):
        records = writeback_records()
        result = verify_writeback(records)
        rename, append = result["first-rename"], result["failed-destination-append"]
        self.assertTrue(rename["orphan_survived"])
        self.assertEqual(rename["orphan_sha256"], digest("unpublished heap bytes"))
        self.assertEqual(rename["replayed_inputs"], [5, 0])
        self.assertTrue(append["first_line_survived"])
        self.assertEqual(append["recorder_journal_sha256"], digest("recorder-append"))
        self.assertEqual(append["destination_sequences"], [15, 16, 17])
        for phase in result:
            self.assertEqual(result[phase]["writeback"],
                             records[phase]["interrupted"]["cut"]["writeback"])

    def test_writeback_requires_both_survivors(self):
        for records, message in (
            (writeback_records(orphan_survives=False), "unpublished heap did not survive"),
            (writeback_records(line_survives=False), "first recorder line did not survive"),
        ):
            with self.subTest(message=message):
                with self.assertRaisesRegex(ValueError, message):
                    verify_writeback(records)

    def test_writeback_requires_same_orphan_bytes(self):
        ref = digest(SUCCESSOR)
        for digests, message in (
            ({}, "missing or invalid orphan heap digest"),
            ({ref: "bogus"}, "missing or invalid orphan heap digest"),
            ({ref: digest("different heap bytes")}, "unpublished heap bytes changed"),
        ):
            with self.subTest(digests=digests):
                records = writeback_records()
                records["first-rename"]["recovered"]["before"]["heapDigests"] = digests
                with self.assertRaisesRegex(ValueError, message):
                    verify_writeback(records)

    def test_writeback_requires_a_dwell_with_the_daemon_stopped(self):
        for phase in ("first-rename", "failed-destination-append"):
            for field, value, message in (
                ("elapsedMs", 44_999, "shorter than 45 seconds"),
                ("elapsedMs", "45000", "invalid writeback elapsedMs"),
                ("dirtyExpireCentisecs", True, "invalid writeback dirtyExpireCentisecs"),
                ("dirtyWritebackCentisecs", -1, "invalid writeback dirtyWritebackCentisecs"),
                ("stoppedBefore", False, "not observed stopped"),
                ("stoppedAfter", 1, "not observed stopped"),
            ):
                with self.subTest(phase=phase, field=field, value=value):
                    records = writeback_records()
                    records[phase]["interrupted"]["cut"]["writeback"][field] = value
                    with self.assertRaisesRegex(ValueError, message):
                        verify_writeback(records)

    def test_writeback_requires_a_complete_recorder_line_at_each_cut_and_remount(self):
        for boot, stage in (("interrupted", "cut"), ("sync", "before"), ("sync", "cut"),
                            ("recovered", "before")):
            with self.subTest(boot=boot, stage=stage):
                records = writeback_records()
                records["failed-destination-append"][boot][stage]["recorderTerminated"] = False
                with self.assertRaisesRegex(ValueError, "recorder journal is missing its final newline"):
                    verify_writeback(records)

    def test_writeback_dwell_is_only_at_the_first_cut(self):
        records = writeback_records()
        append = records["failed-destination-append"]
        append["sync"]["cut"]["writeback"] = dict(append["interrupted"]["cut"]["writeback"])
        with self.assertRaisesRegex(ValueError, "recovery sync interruption had a writeback dwell"):
            verify_writeback(records)



RECORDER_ID = "a1" * 16
RECORDER_HEADER = '{"base":3}\n'
FIRST_MARKER_LINE = '{"b64":"c3luYw==","hubSequence":"15"}\n'
RECORDER_COMPLETE = (
    RECORDER_HEADER + FIRST_MARKER_LINE
    + '{"b64":"am9i","hubSequence":"16"}\n'
    + '{"b64":"bmVzdGVk","hubSequence":"17"}\n'
)


def short_append_records(repair_survives=True):
    result = {}
    for phase, omitted in (("effect-no-newline", 1), ("effect-partial", 2)):
        trial = dict(zip(("seed", "control", "interrupted", "recovered", "repeated", "sync"),
                         effects_records(), strict=True))
        for boot in trial.values():
            for record in boot.values():
                record.update(recorderId=RECORDER_ID, recorderTerminated=True)

        baseline = trial["seed"]["done"]
        control = trial["control"]["ready"]
        cut = trial["interrupted"]["cut"]
        remount = trial["sync"]["before"]
        repair_cut = trial["sync"]["cut"]
        remount_again = trial["recovered"]["before"]
        recovered = trial["recovered"]["ready"]
        header_digest = digest(RECORDER_HEADER)
        retained_count = int(omitted == 1)
        short = RECORDER_HEADER + FIRST_MARKER_LINE[:-omitted]
        repaired = RECORDER_HEADER + (FIRST_MARKER_LINE if retained_count else "")
        for record, image, count in (
            (baseline, RECORDER_HEADER, 0),
            (trial["control"]["before"], RECORDER_HEADER, 0),
            (trial["interrupted"]["before"], RECORDER_HEADER, 0),
            (control, RECORDER_COMPLETE, 3),
            (cut, short, retained_count),
            (remount, short, retained_count),
            (repair_cut, repaired, retained_count),
            (remount_again, repaired if repair_survives else short, retained_count),
            (recovered, RECORDER_COMPLETE, 3),
        ):
            record.update(recorderHeader=header_digest, recorderJournal=digest(image),
                          recorderJournalEnd=3 + count, recorderTerminated=image.endswith("\n"),
                          markers=control["markers"][:count], markerIndices=control["markerIndices"][:count])

        cut.update(phase=phase, writeback={
            "elapsedMs": 45_000, "dirtyExpireCentisecs": 3000, "dirtyWritebackCentisecs": 500,
            "stoppedBefore": True, "stoppedAfter": True,
        })
        destination = f"/state/daemon/workers/{RECORDER_ID}/journal.jsonl"
        repair_cut.update(phase="effect-repair-rename", repair={
            "recorderId": RECORDER_ID, "destination": destination,
            "scratch": f"{destination}.00000000-0000-4000-8000-000000000000.tmp",
            "synced": True,
        })
        result[phase] = trial

    return result


def repair_writeback_records():
    records = short_append_records()
    for trial in records.values():
        trial["sync"]["cut"]["writeback"] = {
            **trial["interrupted"]["cut"]["writeback"], "elapsedMs": 45_123,
        }
    return records


class ShortAppendOracleTest(unittest.TestCase):
    def test_short_appends_allow_either_repair_outcome(self):
        for survives in (True, False):
            with self.subTest(survives=survives):
                checks = verify_short_appends(short_append_records(survives))
                for phase, omitted in (("effect-no-newline", 1), ("effect-partial", 2)):
                    check = checks[phase]
                    short = RECORDER_HEADER + FIRST_MARKER_LINE[:-omitted]
                    repaired = RECORDER_HEADER + (FIRST_MARKER_LINE if omitted == 1 else "")
                    self.assertIs(check["repair_survived"], survives)
                    self.assertEqual(check["short_journal_sha256"], digest(short))
                    self.assertEqual(check["repaired_journal_sha256"], digest(repaired))
                    self.assertEqual(check["second_remount_journal_sha256"],
                                     digest(repaired if survives else short))
                    self.assertEqual(check["recovered_journal_sha256"], digest(RECORDER_COMPLETE))
                    self.assertEqual(check["destination_sequences"], [15, 16, 17])
                    self.assertEqual(check["recovered_counts"], [1, 1])

    def test_short_appends_require_both_trials_with_one_seed_and_control(self):
        for boot in ("seed", "control"):
            with self.subTest(boot=boot):
                records = short_append_records()
                row = next(iter(records["effect-no-newline"][boot].values()))
                row["recorderDelivery"] = "100"
                with self.assertRaisesRegex(ValueError, "must share one seed and control"):
                    verify_short_appends(records)
        records = short_append_records()
        del records["effect-partial"]
        with self.assertRaisesRegex(ValueError, "expected both short append trials"):
            verify_short_appends(records)

    def test_short_appends_require_same_recorder_id(self):
        records = short_append_records()
        records["effect-partial"]["sync"]["before"]["recorderId"] = "b2" * 16
        with self.assertRaisesRegex(ValueError, "recorder ID changed"):
            verify_short_appends(records)

    def test_partial_object_cannot_be_confused_with_an_empty_suffix(self):
        for boot, stage in (("interrupted", "cut"), ("sync", "before")):
            with self.subTest(boot=boot, stage=stage):
                records = short_append_records()
                row = records["effect-partial"][boot][stage]
                row["recorderJournal"] = digest(RECORDER_HEADER)
                with self.assertRaisesRegex(ValueError, "wrong recorder journal image or positions"):
                    verify_short_appends(records)

    def test_short_appends_check_header_newline_and_marker_positions(self):
        for boot, stage, field, value, message in (
            ("interrupted", "cut", "recorderHeader", digest("wrong header"), "wrong recorder header"),
            ("sync", "before", "recorderTerminated", True, "wrong recorder terminal newline"),
            ("sync", "cut", "recorderTerminated", False, "wrong recorder terminal newline"),
            ("recovered", "before", "recorderTerminated", False, "wrong recorder terminal newline"),
            ("interrupted", "cut", "markerIndices", [], "wrong marker positions"),
            ("sync", "before", "recorderJournalEnd", 3, "wrong recorder journal image or positions"),
        ):
            with self.subTest(boot=boot, stage=stage, field=field):
                records = short_append_records()
                trial = records["effect-no-newline"]
                if field == "recorderHeader":
                    # Keep both interruption witnesses consistent with each other.
                    trial["sync"]["before"][field] = value
                    trial["sync"]["cut"][field] = value
                    trial["recovered"]["before"][field] = value
                trial[boot][stage][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_short_appends(records)

    def test_short_appends_validate_repair_witness_and_dwell(self):
        for field, value, message in (
            ("synced", False, "missing synced recorder repair witness"),
            ("recorderId", "b2" * 16, "missing synced recorder repair witness"),
            ("destination", "/unrelated/journal.jsonl", "wrong recorder repair destination"),
            ("scratch", "/unrelated/journal.jsonl.tmp", "wrong recorder repair scratch path"),
        ):
            with self.subTest(field=field):
                records = short_append_records()
                records["effect-partial"]["sync"]["cut"]["repair"][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_short_appends(records)

        records = short_append_records()
        partial = records["effect-partial"]
        partial["interrupted"]["cut"]["writeback"]["elapsedMs"] = 44_999
        with self.assertRaisesRegex(ValueError, "shorter than 45 seconds"):
            verify_short_appends(records)
        partial["interrupted"]["cut"]["writeback"]["elapsedMs"] = 45_000
        partial["sync"]["cut"]["writeback"] = partial["interrupted"]["cut"]["writeback"]
        with self.assertRaisesRegex(ValueError, "repair rename interruption had a writeback dwell"):
            verify_short_appends(records)

    def test_short_appends_require_the_repaired_image_at_rename(self):
        records = short_append_records()
        trial = records["effect-no-newline"]
        trial["sync"]["cut"]["recorderJournal"] = trial["sync"]["before"]["recorderJournal"]
        with self.assertRaisesRegex(ValueError, "repair rename boundary: wrong recorder journal image"):
            verify_short_appends(records)

    def test_short_appends_reject_unrecognized_second_remount(self):
        records = short_append_records()
        records["effect-partial"]["recovered"]["before"]["recorderJournal"] = digest(RECORDER_COMPLETE)
        with self.assertRaisesRegex(ValueError, "unexpected recorder image after repair remount"):
            verify_short_appends(records)

    def test_short_appends_require_exact_complete_journal_even_if_control_matches(self):
        records = short_append_records()
        for trial in records.values():
            for boot in ("control", "recovered"):
                trial[boot]["ready"]["recorderJournal"] = digest("wrong shared bytes")
        with self.assertRaisesRegex(ValueError, "short append control: wrong recorder journal image"):
            verify_short_appends(records)

    def test_short_appends_require_original_queue_and_replay(self):
        for boot, stage, field, value, message in (
            ("sync", "cut", "queue", [], "repair rename boundary: queue changed"),
            ("recovered", "before", "queue", [], "repair remount: queue changed"),
            ("recovered", "ready", "sourceEvents", [], "expected exactly one source dispatch and batch"),
        ):
            with self.subTest(boot=boot, stage=stage, field=field):
                records = short_append_records()
                records["effect-no-newline"][boot][stage][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_short_appends(records)


class RepairWritebackOracleTest(unittest.TestCase):
    def test_repair_writeback_reports_both_distinct_dwells_and_replacements(self):
        records = repair_writeback_records()
        checks = verify_repair_writeback(records)
        self.assertEqual(set(checks), {"effect-no-newline", "effect-partial"})
        for phase, trial in records.items():
            with self.subTest(phase=phase):
                result = checks[phase]
                self.assertIs(result["repair_survived"], True)
                self.assertEqual(result["writeback"], trial["interrupted"]["cut"]["writeback"])
                self.assertEqual(result["repair_writeback"], trial["sync"]["cut"]["writeback"])
                self.assertEqual(result["second_remount_journal_sha256"], result["repaired_journal_sha256"])
                self.assertEqual(result["recovered_journal_sha256"], digest(RECORDER_COMPLETE))
                self.assertEqual(result["destination_sequences"], [15, 16, 17])
                self.assertEqual(result["recovered_counts"], [1, 1])

    def test_repair_writeback_requires_each_replacement_before_startup(self):
        for phase in ("effect-no-newline", "effect-partial"):
            with self.subTest(phase=phase):
                records = repair_writeback_records()
                trial = records[phase]
                trial["recovered"]["before"] = deepcopy(trial["sync"]["before"])
                with self.assertRaisesRegex(ValueError, f"{phase}: repaired recorder journal did not survive"):
                    verify_repair_writeback(records)

    def test_repair_writeback_requires_both_stopped_daemon_dwells(self):
        for boot, field, value, message in (
            ("interrupted", "elapsedMs", 44_999, "shorter than 45 seconds"),
            ("sync", "elapsedMs", 44_999, "shorter than 45 seconds"),
            ("sync", "stoppedBefore", False, "daemon was not observed stopped"),
            ("sync", "stoppedAfter", False, "daemon was not observed stopped"),
        ):
            with self.subTest(boot=boot, field=field):
                records = repair_writeback_records()
                records["effect-partial"][boot]["cut"]["writeback"][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_repair_writeback(records)

        records = repair_writeback_records()
        del records["effect-no-newline"]["sync"]["cut"]["writeback"]
        with self.assertRaisesRegex(ValueError, "missing writeback witness"):
            verify_repair_writeback(records)

    def test_repair_writeback_still_requires_exact_replay_and_both_reads(self):
        for boot, event, field, value, message in (
            ("recovered", "ready", "sourceEvents", [], "expected exactly one source dispatch and batch"),
            ("recovered", "ready", "markers", [], "wrong destination marker bytes or sequences"),
            ("recovered", "done", "count", "2", "effect count is not one"),
            ("repeated", "ready", "sourceEvents", [{}], "ordinary restart replayed source events"),
            ("repeated", "done", "names", ["sync", "job"], "wrong guest marker order or count"),
        ):
            with self.subTest(boot=boot, event=event, field=field):
                records = repair_writeback_records()
                records["effect-no-newline"][boot][event][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_repair_writeback(records)


if __name__ == "__main__":
    unittest.main()
