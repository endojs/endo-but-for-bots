"""Exercise the qualification oracle with valid and inconsistent records."""

from copy import deepcopy
import hashlib
import unittest

from power_oracle import verify_checkpoint, verify_effects


NAMES = ["sync", "job", "nested"]
PREDECESSOR, SUCCESSOR, CLOSED = "1" * 32, "2" * 32, "3" * 32


def position(token=PREDECESSOR, cut=4, outbound=9, delivery=7):
    return {"ref": "heap.sqlite", "token": token, "cut": cut,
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
    return (
        phase,
        action(done=baseline),
        action(before=baseline, cut={**cut, "phase": phase}),
        resolved,
        action(before=selected, ready=selected, done={**done, "count": "1"}),
        action(before=done, ready=done, done={**done, "count": "1"}),
    )


def rename_undo_records():
    records = checkpoint_records("promotion-rename")
    cut = records[2]["cut"]
    before = {**cut, "meta": meta(position(), pendingSnapshot=position(SUCCESSOR, 5, 10, 8))}
    records[4]["before"] = {**before, "event": "before"}
    records[4]["ready"].update(journalBase=5, journal=digest("owner-5-5"))
    return records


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


if __name__ == "__main__":
    unittest.main()
