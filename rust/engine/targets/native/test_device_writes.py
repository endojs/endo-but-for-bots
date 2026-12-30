"""Exercise the block-write result checks without booting a guest."""

import unittest
from copy import deepcopy

from device_writes import verify_daemon_writes, verify_device_writes, write_regressions


def observations(*, legacy_sectors=64, incremental_sectors=8):
    rows = []
    for size in (16, 100):
        for mode, active_sectors in (("legacy", legacy_sectors),
                                     ("incremental", incremental_sectors)):
            # A new guest boots for each paired size and mode.
            sectors = writes = flushes = 0
            for workload in ("control", "idle", "resident", "clean", "scalar", "sparse"):
                active = workload in ("clean", "scalar", "sparse")
                dirty = workload in ("scalar", "sparse")
                if not active:
                    counts = (0, 0, 0, 0, 0)
                elif mode == "legacy":
                    counts = (10, 10, 10, 5, 15 if dirty else 5)
                else:
                    counts = (0, 0, 5, 5 if dirty else 0, 20 if dirty else 0)
                copies, hashes, starts, requests, state_writes = counts
                image_bytes = size * 1024**2 + 4096
                copy_samples = []
                if copies:
                    published = [image_bytes + delta for delta in (0, 4096, 8192, 4096, 0, 16384)]
                    for wake, snapshot in zip(published, published[1:]):
                        copy_samples.extend([
                            {"phase": "wake", "bytes": str(wake)},
                            {"phase": "snapshot", "bytes": str(snapshot)},
                        ])
                samples = []
                for _ in range(5 if active else 1):
                    # Quiet controls may still observe filesystem traffic.
                    quiet_sectors = 2 if workload == "resident" else 0
                    delta = active_sectors if active else quiet_sectors
                    samples.append({
                        "sectorsBefore": sectors,
                        "sectorsAfter": sectors + delta,
                        "writesBefore": writes,
                        "writesAfter": writes + bool(delta),
                        "flushesBefore": flushes,
                        "flushesAfter": flushes + 1,
                        "elapsedMs": 25_000 if workload in ("idle", "resident") else 0.5,
                    })
                    # Allow unmeasured work between samples and cases.
                    sectors += delta + 8
                    writes += bool(delta) + 1
                    flushes += 2
                rows.append({
                    "payloadMiB": size,
                    "mode": mode,
                    "workload": workload,
                    "imageBytes": image_bytes,
                    "heapCopies": copies,
                    "heapHashes": hashes,
                    "heapCopySamples": copy_samples,
                    "workerStarts": starts,
                    "snapshotRequests": requests,
                    "metadataAndJournalWrites": state_writes,
                    "finalCut": 6 if dirty else 1,
                    "verifiedCounter": 6 if workload == "scalar" else 1,
                    "samples": samples,
                })
    return rows


def case(rows, workload, mode="incremental"):
    return next(row for row in rows if row["payloadMiB"] == 100
                and row["mode"] == mode and row["workload"] == workload)


class DeviceWritesTest(unittest.TestCase):
    def test_reports_raw_deltas_without_subtracting_controls(self):
        result = verify_device_writes(observations())
        self.assertEqual(len(result), 24)
        self.assertEqual(write_regressions(result), [])
        self.assertEqual(case(result, "scalar"), {
            "payloadMiB": 100, "mode": "incremental", "workload": "scalar",
            "bytesWritten": 5 * 8 * 512, "writesCompleted": 5,
            "flushesCompleted": 5, "elapsedMs": 2.5,
        })
        self.assertEqual(case(result, "resident")["bytesWritten"], 2 * 512)
        self.assertEqual(case(result, "control")["flushesCompleted"], 1)

    def test_requires_complete_case_inventory(self):
        rows = observations()
        with self.assertRaisesRegex(ValueError, "missing device-write cases"):
            verify_device_writes(rows[:-1])
        with self.assertRaisesRegex(ValueError, "duplicate case"):
            verify_device_writes(rows + [rows[0]])
        rows[0]["workload"] = "unrecognized"
        with self.assertRaisesRegex(ValueError, "unexpected device-write case"):
            verify_device_writes(rows)

    def test_requires_expected_logical_work_and_verified_state(self):
        for workload, field, invalid in (
            ("idle", "workerStarts", True),
            ("resident", "metadataAndJournalWrites", 1),
            ("clean", "heapCopies", 1),
            ("clean", "heapHashes", 1),
            ("clean", "snapshotRequests", 5),
            ("clean", "workerStarts", 4),
            ("scalar", "metadataAndJournalWrites", 0),
            ("scalar", "finalCut", 5),
            ("scalar", "verifiedCounter", 1),
            ("sparse", "snapshotRequests", 0),
            ("sparse", "verifiedCounter", 6),
            ("sparse", "imageBytes", 1),
        ):
            with self.subTest(workload=workload, field=field):
                rows = observations()
                case(rows, workload)[field] = invalid
                with self.assertRaises(ValueError):
                    verify_device_writes(rows)
        rows = observations()
        case(rows, "clean", mode="legacy")["heapCopies"] = 0
        with self.assertRaisesRegex(ValueError, "expected heapCopies=10"):
            verify_device_writes(rows)

    def test_rejects_missing_or_unexpected_heap_copy_samples(self):
        rows = observations()
        del case(rows, "clean", mode="legacy")["heapCopySamples"]
        with self.assertRaisesRegex(ValueError, "expected 10 heap copy samples"):
            verify_device_writes(rows)
        rows = observations()
        case(rows, "scalar", mode="legacy")["heapCopySamples"].pop()
        with self.assertRaisesRegex(ValueError, "expected 10 heap copy samples"):
            verify_device_writes(rows)
        for mode, workload in (("legacy", "control"), ("legacy", "idle"),
                               ("legacy", "resident"), ("incremental", "scalar")):
            with self.subTest(mode=mode, workload=workload):
                rows = observations()
                row = case(rows, workload, mode=mode)
                row["heapCopySamples"].append({"phase": "wake", "bytes": str(row["imageBytes"])})
                with self.assertRaisesRegex(ValueError, "expected 0 heap copy samples"):
                    verify_device_writes(rows)

    def test_device_wake_lengths_follow_the_published_heap(self):
        for index, update, message in (
            (0, {"phase": "snapshot"}, "expected phase wake"),
            (1, {"phase": "wake"}, "expected phase snapshot"),
            (0, {"bytes": str(100 * 1024**2)}, "wake must copy the published heap length"),
            (2, {"bytes": str(100 * 1024**2 + 4096)}, "wake must copy the published heap length"),
            (9, {"bytes": str(100 * 1024**2 - 1)}, "copy is smaller than its retained payload"),
        ):
            with self.subTest(index=index, update=update):
                rows = observations()
                sample = case(rows, "scalar", mode="legacy")["heapCopySamples"][index]
                sample.update(update)
                with self.assertRaisesRegex(ValueError, message):
                    verify_device_writes(rows)

    def test_heap_copy_samples_require_decimal_byte_strings(self):
        for length in (None, 104_865_792, True, "", "104865792.0", "104865792e0",
                       "104_865_792", "+104865792", "-104865792", "0104865792",
                       "104865792\n", " 104865792", "１０４８６５７９２"):
            with self.subTest(length=length):
                rows = observations()
                case(rows, "scalar", mode="legacy")["heapCopySamples"][1]["bytes"] = length
                with self.assertRaisesRegex(ValueError, "expected bytes as a decimal string"):
                    verify_device_writes(rows)
        rows = observations()
        case(rows, "scalar", mode="legacy")["heapCopySamples"][1] = {"phase": "snapshot"}
        with self.assertRaisesRegex(ValueError, "expected a record with phase and bytes"):
            verify_device_writes(rows)

    def test_rejects_missing_samples_and_invalid_sample_fields(self):
        rows = observations()
        case(rows, "clean")["samples"].pop()
        with self.assertRaisesRegex(ValueError, "expected 5 block counter samples"):
            verify_device_writes(rows)
        for field, invalid in (("elapsedMs", float("inf")), ("elapsedMs", False),
                               ("sectorsBefore", None), ("writesAfter", -1),
                               ("flushesAfter", 1.5)):
            with self.subTest(field=field, invalid=invalid):
                rows = observations()
                case(rows, "control")["samples"][0][field] = invalid
                with self.assertRaisesRegex(ValueError, f"invalid {field}"):
                    verify_device_writes(rows)

    def test_rejects_counters_regressing_within_or_between_samples(self):
        for index in (0, 1):
            with self.subTest(index=index):
                rows = observations()
                sample = case(rows, "clean")["samples"][index]
                sample["sectorsAfter"] = sample["sectorsBefore"] - 1
                with self.assertRaisesRegex(ValueError, "sectors counter regressed"):
                    verify_device_writes(rows)
        rows = observations()
        sample = case(rows, "clean")["samples"][1]
        sample["writesBefore"] = case(rows, "clean")["samples"][0]["writesBefore"]
        with self.assertRaisesRegex(ValueError, "writes counter regressed"):
            verify_device_writes(rows)

    def test_rejects_counter_reset_between_workloads_of_the_same_boot(self):
        rows = observations()
        sample = case(rows, "idle")["samples"][0]
        sample["flushesBefore"], sample["flushesAfter"] = (0, 1)
        with self.assertRaisesRegex(ValueError, "100 MiB incremental idle .*regressed"):
            verify_device_writes(rows)

    def test_write_sectors_need_completed_requests(self):
        rows = observations()
        sample = case(rows, "sparse")["samples"][0]
        sample["writesAfter"] = sample["writesBefore"]
        with self.assertRaisesRegex(ValueError, "inconsistent write sectors"):
            verify_device_writes(rows)

    def test_flush_only_write_is_possible_but_cannot_publish_dirty_data(self):
        rows = observations()
        sample = case(rows, "control")["samples"][0]
        sample["writesAfter"] += 1
        result = case(verify_device_writes(rows), "control")
        self.assertEqual(result["bytesWritten"], 0)
        self.assertEqual(result["writesCompleted"], 1)
        self.assertEqual(result["flushesCompleted"], 1)
        sample = case(rows, "scalar")["samples"][0]
        sample["sectorsAfter"] = sample["sectorsBefore"]
        with self.assertRaisesRegex(ValueError, "dirty checkpoint recorded no block writes"):
            verify_device_writes(rows)

    def test_requires_25_seconds_of_quiet_observation(self):
        for workload in ("idle", "resident"):
            with self.subTest(workload=workload):
                rows = observations()
                case(rows, workload)["samples"][0]["elapsedMs"] = 24_999.5
                with self.assertRaisesRegex(ValueError, "less than 25 seconds"):
                    verify_device_writes(rows)

    def test_rejects_dirty_cycles_with_no_block_writes(self):
        for mode in ("legacy", "incremental"):
            for workload in ("scalar", "sparse"):
                with self.subTest(mode=mode, workload=workload):
                    rows = observations()
                    sample = case(rows, workload, mode)["samples"][1]
                    sample["writesAfter"] = sample["writesBefore"]
                    sample["sectorsAfter"] = sample["sectorsBefore"]
                    with self.assertRaisesRegex(ValueError, "dirty checkpoint recorded no block writes"):
                        verify_device_writes(rows)

    def test_requires_strictly_fewer_active_write_bytes(self):
        for sectors in (64, 128):
            with self.subTest(sectors=sectors):
                rows = observations(incremental_sectors=sectors)
                totals = verify_device_writes(rows)
                self.assertEqual(len(totals), 24)
                self.assertEqual(len(write_regressions(totals)), 6)


def add_worker_timings(samples):
    # The first window starts after the two workers have checkpointed.
    baseline = {name: {"count": 1, "milliseconds": 2.5} for name in
                ("coldStart", "restore", "init", "replay", "live", "checkpoint", "sleepSnapshot", "sleep")}
    for worker in range(2):
        previous = deepcopy(baseline)
        for sample in samples:
            if worker == 0:
                sample["workerTimings"] = []
            after = deepcopy(previous)
            restore = int(sample["wakes"] > worker)
            deliveries = sample["deliveries"] // 2 + int(worker == 0 and sample["deliveries"] % 2)
            if sample["workload"] == "asleep" and sample["wakes"] == 1:
                deliveries = sample["deliveries"] if worker == 0 else 0
            sleeping = int(sample["workload"] == "sleep")
            for phase, count in (("restore", restore), ("replay", restore), ("live", deliveries - restore),
                                 ("sleepSnapshot", sleeping), ("sleep", sleeping)):
                after[phase]["count"] += count
                after[phase]["milliseconds"] += count * 1.25
            sample["workerTimings"].append({
                "workerId": f"{worker:032x}", "before": deepcopy(previous), "after": after,
            })
            previous = after


def daemon_observation():
    samples = []
    for index, workload in enumerate(
        ("control", "asleep", "inspect", "firstRead", "resident", "reads", "sleep")
    ):
        answer_count = {"firstRead": 1, "reads": 5}.get(workload, 0)
        # Each sample has real storage traffic, including quiet windows.
        store = {category: {"writes": 1, "bytes": 99}
                 for category in ("hub", "journal", "metadata", "other")}
        store["journal"].update(appends=int(answer_count > 0), gcAnswers=0)
        samples.append({
            "workload": workload,
            "sectorsBefore": 8 * index, "sectorsAfter": 8 * index + 4,
            "writesBefore": 2 * index, "writesAfter": 2 * index + 1,
            "flushesBefore": index, "flushesAfter": index + 1,
            "elapsedMs": 25_000 if workload in ("asleep", "resident") else 1.5,
            "awakeBefore": 2 if index >= 4 else 0,
            "awakeAfter": 2 if 3 <= index <= 5 else 0,
            "inspections": 5 if workload == "inspect" else 0,
            "answers": [1] * answer_count,
            "wakes": 2 if workload == "firstRead" else 0,
            "deliveries": 2 * answer_count,
            "snapshots": 2 if workload == "sleep" else 0,
            "store": store,
        })
    add_worker_timings(samples)
    hub_trials = []
    for index, publications in enumerate((0, 128, 2048), start=len(samples)):
        extra_bytes = publications * 100
        trial = deepcopy(samples[5])
        trial.update(
            sectorsBefore=16 * index, sectorsAfter=16 * index + index,
            writesBefore=2 * index, writesAfter=2 * index + 1,
            flushesBefore=index, flushesAfter=index + 1,
            extraPublications=publications, extraBytes=extra_bytes,
            hubBytesBefore=1500 + extra_bytes, hubBytesAfter=1511 + extra_bytes,
            verifiedPublications=publications, verifiedCounter=1,
        )
        # Match operations, while allowing journal bytes, hub serialization and
        # filesystem effects to vary across the three windows.
        trial["store"]["hub"].update(writes=7, bytes=(1506 + extra_bytes) * 7 + index)
        trial["store"]["journal"].update(writes=10, appends=10, gcAnswers=1, bytes=512 + index)
        hub_trials.append(trial)
    return {"samples": samples, "verifiedCounter": 1, "hubTrials": hub_trials}


class DaemonWritesTest(unittest.TestCase):
    def test_worker_timings_require_two_consistent_identities(self):
        for invalid in (None, "00000000", "0" * 32, "f" * 32):
            with self.subTest(invalid=invalid):
                observation = daemon_observation()
                observation["hubTrials"][0]["workerTimings"][1]["workerId"] = invalid
                with self.assertRaisesRegex(ValueError, "full worker IDs"):
                    verify_daemon_writes(observation)
        observation = daemon_observation()
        observation["samples"][2]["workerTimings"].pop()
        with self.assertRaisesRegex(ValueError, "two worker timing rows"):
            verify_daemon_writes(observation)

    def test_worker_times_must_correspond_to_settled_attempts(self):
        for field, invalid in (("count", True), ("count", 0), ("milliseconds", -1),
                               ("milliseconds", 3), ("milliseconds", float("inf")),
                               ("milliseconds", float("nan")), ("milliseconds", False)):
            with self.subTest(field=field, invalid=invalid):
                observation = daemon_observation()
                row = observation["samples"][2]["workerTimings"][1]
                row["after"]["live"][field] = invalid
                with self.assertRaisesRegex(ValueError, "worker .*live"):
                    verify_daemon_writes(observation)
        observation = daemon_observation()
        observation["samples"][5]["workerTimings"][0]["before"]["restore"]["count"] = 0
        with self.assertRaisesRegex(ValueError, "restore counter regressed"):
            verify_daemon_writes(observation)

    def test_worker_counts_match_the_independent_engine(self):
        for index, phase, message in (
            (2, "live", "disagree"), (3, "restore", "wake by journal"),
            (4, "init", "unexpected boot"), (5, "live", "disagree"),
            (6, "sleep", "explicit sleep"), (6, "sleepSnapshot", "explicit sleep"),
        ):
            with self.subTest(index=index, phase=phase):
                observation = daemon_observation()
                row = observation["samples"][index]["workerTimings"][0]
                row["after"][phase]["count"] += 1
                with self.assertRaisesRegex(ValueError, message):
                    verify_daemon_writes(observation)
        observation = daemon_observation()
        rows = observation["hubTrials"][2]["workerTimings"]
        rows[0]["after"]["live"] = rows[0]["before"]["live"]
        rows[1]["after"]["live"]["count"] += 5
        with self.assertRaisesRegex(ValueError, "read missed one worker"):
            verify_daemon_writes(observation)

    def test_reports_windows_and_keeps_quiet_writes(self):
        result = verify_daemon_writes(daemon_observation())
        self.assertEqual([row["workload"] for row in result[:7]],
                         ["control", "asleep", "inspect", "firstRead",
                          "resident", "reads", "sleep"])
        self.assertEqual(result[4], {
            "workload": "resident", "bytesWritten": 4 * 512,
            "writesCompleted": 1, "flushesCompleted": 1, "elapsedMs": 25_000,
        })

    def test_rejects_unverified_state_or_changed_window_inventory(self):
        for field, invalid in (("verifiedCounter", True), ("verifiedCounter", 2),
                               ("samples", [])):
            with self.subTest(field=field, invalid=invalid):
                observation = daemon_observation()
                observation[field] = invalid
                with self.assertRaises(ValueError):
                    verify_daemon_writes(observation)
        observation = daemon_observation()
        samples = observation["samples"]
        samples[1], samples[2] = samples[2], samples[1]
        with self.assertRaisesRegex(ValueError, "sample for asleep"):
            verify_daemon_writes(observation)

    def test_rejects_invalid_sample_work(self):
        for index, field, invalid in (
            (0, "wakes", 1),
            (0, "deliveries", 1),
            (0, "snapshots", 1),
            (1, "awakeBefore", 1),
            (1, "wakes", 1),
            (1, "snapshots", 1),
            (1, "elapsedMs", 24_999.5),
            (2, "awakeAfter", 1),
            (2, "wakes", 1),
            (2, "deliveries", 1),
            (2, "snapshots", 1),
            (2, "inspections", 4),
            (3, "answers", [True]),
            (3, "awakeAfter", 1),
            (3, "wakes", 1),
            (4, "awakeBefore", 0),
            (4, "awakeAfter", 1),
            (4, "wakes", 1),
            (4, "snapshots", 1),
            (4, "elapsedMs", 24_999.5),
            (5, "answers", [1] * 4),
            (5, "deliveries", 4),
            (5, "sectorsAfter", 40),
            (5, "wakes", 1),
            (6, "snapshots", 1),
            (6, "sectorsAfter", 48),
        ):
            with self.subTest(index=index, field=field):
                observation = daemon_observation()
                observation["samples"][index][field] = invalid
                with self.assertRaises(ValueError):
                    verify_daemon_writes(observation)

    def test_background_deliveries_during_no_request_windows(self):
        for awake_after, deliveries, gc_answers in ((0, 0, 0), (1, 1, 1), (2, 3, 1), (1, 2, 0)):
            with self.subTest(awake_after=awake_after, deliveries=deliveries, gc_answers=gc_answers):
                observation = daemon_observation()
                asleep = observation["samples"][1]
                asleep.update(awakeAfter=awake_after, wakes=awake_after, deliveries=deliveries)
                asleep["store"]["journal"].update(
                    writes=deliveries + 1, appends=deliveries, gcAnswers=gc_answers
                )
                resident = observation["samples"][4]
                resident["deliveries"] = 2
                resident["store"]["journal"].update(writes=2, appends=2, gcAnswers=1)
                add_worker_timings(observation["samples"])
                self.assertEqual(len(verify_daemon_writes(observation)), 10)

    def test_rejects_asleep_wakes_without_workers_or_deliveries(self):
        for awake_after, wakes, deliveries, message in (
            (3, 3, 3, "wakes must match"),
            (2, 1, 2, "wakes must match"),
            (2, 2, 1, "at least one delivery per wake"),
        ):
            with self.subTest(awake_after=awake_after, wakes=wakes, deliveries=deliveries):
                observation = daemon_observation()
                asleep = observation["samples"][1]
                asleep.update(awakeAfter=awake_after, wakes=wakes, deliveries=deliveries)
                asleep["store"]["journal"].update(writes=deliveries, appends=deliveries)
                with self.assertRaisesRegex(ValueError, message):
                    verify_daemon_writes(observation)

    def test_requires_journal_append_for_each_no_request_delivery(self):
        for index in (1, 4):
            for appends in (0, 2):
                with self.subTest(index=index, appends=appends):
                    observation = daemon_observation()
                    sample = observation["samples"][index]
                    sample["deliveries"] = 1
                    sample["store"]["journal"].update(writes=2, appends=appends)
                    with self.assertRaisesRegex(ValueError, "completed appends must match deliveries"):
                        verify_daemon_writes(observation)

    def test_rejects_invalid_device_and_store_counters(self):
        for field, invalid, reason in (
            ("sectorsBefore", 3, "sectors counter regressed"),
            ("sectorsAfter", 7, "sectors counter regressed"),
            ("writesAfter", 2, "inconsistent write sectors"),
            ("flushesAfter", True, "invalid flushesAfter"),
            ("elapsedMs", float("nan"), "invalid elapsedMs"),
        ):
            with self.subTest(field=field):
                observation = daemon_observation()
                observation["samples"][1][field] = invalid
                with self.assertRaisesRegex(ValueError, reason):
                    verify_daemon_writes(observation)
        for index, category, field, invalid in (
            (0, "other", "bytes", -1),
            (0, "other", "writes", 0),
            (2, "metadata", "writes", False),
            (3, "hub", "writes", 0),
            (5, "journal", "bytes", 0),
        ):
            with self.subTest(index=index, category=category, field=field):
                observation = daemon_observation()
                observation["samples"][index]["store"][category][field] = invalid
                with self.assertRaisesRegex(ValueError, f"store {category}: .*{field}"):
                    verify_daemon_writes(observation)

    def test_requires_real_journal_appends_for_guest_reads(self):
        for index in (3, 5):
            with self.subTest(index=index):
                observation = daemon_observation()
                observation["samples"][index]["store"]["journal"]["appends"] = 0
                with self.assertRaisesRegex(ValueError, "expected positive appends"):
                    verify_daemon_writes(observation)

    def test_rejects_invalid_or_missing_journal_append_counts(self):
        for invalid, message in ((True, "invalid appends"),
                                 (-1, "invalid appends"),
                                 (2, "completed appends exceed writes")):
            with self.subTest(invalid=invalid):
                observation = daemon_observation()
                observation["samples"][0]["store"]["journal"]["appends"] = invalid
                with self.assertRaisesRegex(ValueError, message):
                    verify_daemon_writes(observation)
        observation = daemon_observation()
        del observation["samples"][0]["store"]["journal"]["appends"]
        with self.assertRaisesRegex(ValueError, "invalid appends"):
            verify_daemon_writes(observation)

    def test_rejects_invalid_or_missing_journal_gc_answer_counts(self):
        for invalid, message in ((True, "invalid gcAnswers"),
                                 (-1, "invalid gcAnswers"),
                                 (1, "gcAnswers exceeds completed appends")):
            with self.subTest(invalid=invalid):
                observation = daemon_observation()
                observation["samples"][0]["store"]["journal"]["gcAnswers"] = invalid
                with self.assertRaisesRegex(ValueError, message):
                    verify_daemon_writes(observation)
        observation = daemon_observation()
        del observation["samples"][0]["store"]["journal"]["gcAnswers"]
        with self.assertRaisesRegex(ValueError, "invalid gcAnswers"):
            verify_daemon_writes(observation)


class HubGrowthTest(unittest.TestCase):
    def test_reports_measured_and_expected_hub_bytes_and_raw_device_totals(self):
        result = verify_daemon_writes(daemon_observation())
        baseline, small, large = result[7:]
        self.assertEqual(baseline["extraPublications"], 0)
        self.assertEqual(baseline["incrementalHubBytes"], 0)
        self.assertEqual(baseline["expectedIncrementalHubBytes"], 0)
        self.assertEqual(small, {
            "workload": "reads",
            "extraPublications": 128,
            "extraBytes": 12_800,
            "hubBytesBefore": 14_300,
            "hubBytesAfter": 14_311,
            "hubWrites": 7,
            "hubBytes": 14_306 * 7 + 8,
            "incrementalHubBytes": 89_601,
            "expectedIncrementalHubBytes": 89_600,
            "bytesWritten": 8 * 512,
            "writesCompleted": 1,
            "flushesCompleted": 1,
            "elapsedMs": 1.5,
        })
        self.assertEqual(large["extraPublications"], 2048)
        self.assertEqual(large["incrementalHubBytes"], 1_433_602)
        self.assertEqual(large["expectedIncrementalHubBytes"], 1_433_600)
        self.assertEqual(large["bytesWritten"], 9 * 512)

    def test_requires_three_ordered_hub_trials(self):
        observation = daemon_observation()
        del observation["hubTrials"]
        with self.assertRaisesRegex(ValueError, "expected three daemon hub trials"):
            verify_daemon_writes(observation)
        observation = daemon_observation()
        observation["hubTrials"].pop()
        with self.assertRaisesRegex(ValueError, "expected three daemon hub trials"):
            verify_daemon_writes(observation)
        observation = daemon_observation()
        trials = observation["hubTrials"]
        trials[0]["extraPublications"] = 128
        with self.assertRaisesRegex(ValueError, "expected extraPublications=0"):
            verify_daemon_writes(observation)

    def test_requires_resident_reads_with_verified_publications_and_sizes(self):
        for index, field, invalid, message in (
            (0, "workload", "resident", "expected daemon-write sample"),
            (0, "verifiedCounter", 2, "expected verifiedCounter=1"),
            (0, "extraBytes", 1, "expected extraBytes=0"),
            (1, "extraBytes", True, "invalid extraBytes"),
            (1, "extraBytes", 0, "expected extraBytes to increase"),
            (1, "hubBytesBefore", 12_800, "hubBytesBefore must exceed extraBytes"),
            (1, "hubBytesAfter", -1, "invalid hubBytesAfter"),
            (1, "verifiedPublications", 0, "expected verifiedPublications=128"),
            (1, "answers", [1, 1, 1, 1, 2], "expected 5 answers of one"),
            (2, "extraBytes", 12_800, "expected extraBytes to increase"),
            (2, "wakes", 1, "expected wakes=0"),
            (2, "snapshots", 1, "expected snapshots=0"),
            (2, "sectorsAfter", 144, "guest reads recorded no block writes"),
        ):
            with self.subTest(index=index, field=field, invalid=invalid):
                observation = daemon_observation()
                observation["hubTrials"][index][field] = invalid
                with self.assertRaisesRegex(ValueError, message):
                    verify_daemon_writes(observation)

    def test_matches_durable_work_to_the_baseline(self):
        for category, field, invalid, message in (
            (None, "deliveries", 11, "deliveries"),
            ("journal", "appends", 9, "journal appends"),
            ("journal", "gcAnswers", 0, "journal gcAnswers"),
            ("hub", "writes", 8, "hub writes"),
        ):
            with self.subTest(category=category, field=field):
                observation = daemon_observation()
                trial = observation["hubTrials"][2]
                record = trial["store"][category] if category else trial
                record[field] = invalid
                with self.assertRaisesRegex(ValueError, f"{message} must match the baseline"):
                    verify_daemon_writes(observation)

    def test_requires_counters_to_advance_from_main_windows_and_between_trials(self):
        for trial, field in ((0, "writes"), (1, "sectors"), (2, "flushes")):
            with self.subTest(trial=trial, field=field):
                observation = daemon_observation()
                observation["hubTrials"][trial][f"{field}Before"] = 0
                with self.assertRaisesRegex(ValueError, f"hub trial.*{field} counter regressed"):
                    verify_daemon_writes(observation)


if __name__ == "__main__":
    unittest.main()
