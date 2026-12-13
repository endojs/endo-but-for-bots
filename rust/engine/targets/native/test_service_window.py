"""Reconcile passive worker windows and Linux write counters."""

from copy import deepcopy
import json
from pathlib import Path
import unittest

from device_writes import PHASES
from service_window import compare_series, compare_window, ENGINE


def timings(names):
    return {name: {"count": 0, "milliseconds": 0} for name in names}


def endpoint():
    return {
        "at": "2026-12-13T00:00:00.000Z", "monotonicNs": "4000000000",
        "identity": {
            "pid": 11, "startTicks": "7", "listener": "23", "bootId": "fixture",
            "cgroup": "/service", "cgroupInode": "4", "device": "8:2", "revision": "fixture",
        },
        "status": {
            "workers": [
                {"workerId": "a" * 31 + suffix, "awake": awake, "pending": False,
                 "journalLength": 4, "timings": timings(PHASES)}
                for suffix, awake in [("1", True), ("2", False)]
            ],
            "timings": timings(ENGINE),
        },
        "serviceBytes": {"8:0": str(2**60), "8:2": "100"},
        "sectors": str(2**58),
    }


class ServiceWindowTest(unittest.TestCase):
    def setUp(self):
        self.before = endpoint()
        self.after = endpoint()
        self.after.update(at="2026-12-13T00:00:01.000Z", monotonicNs="5000000000",
                          serviceBytes={"8:2": "120", "8:0": str(2**60 + 1)}, sectors=str(2**58 + 3))
        self.window = {"durationMs": 1000, "before": self.before, "after": self.after}
        self.engine = self.after["status"]["timings"]
        self.workers = self.after["status"]["workers"]
        self.first = self.workers[0]

    def activity(self):
        return compare_window(self.window)["activity"]

    def test_quiet_workers_do_not_imply_zero_writes(self):
        self.workers.reverse()
        result = compare_window(self.window)
        self.assertEqual(result["activity"], "quiet")
        self.assertEqual(result["serviceWriteBytes"], {"8:0": "1", "8:2": "20"})
        self.assertEqual(result["volume"], {"device": "8:2", "writtenBytes": "1536"})

    def test_sleep_across_one_or_two_snapshot_attempts(self):
        self.first["awake"] = False
        self.assertEqual(self.activity(), "unsettled")
        self.first["timings"]["sleep"]["count"] = 1
        self.assertEqual(self.activity(), "clean-sleep")
        self.first["timings"]["sleepSnapshot"]["count"] = 1
        self.assertEqual(self.activity(), "unsettled")
        self.engine["snapshot"]["count"] = 1
        self.assertEqual(self.activity(), "sleep-snapshot")
        self.first["timings"]["checkpoint"]["count"] = 1
        self.engine["snapshot"]["count"] = 2
        self.assertEqual(self.activity(), "mixed")

    def test_distinguish_resident_call_from_waking_delivery(self):
        self.engine["delivery"]["count"] = 1
        self.assertEqual(self.activity(), "unsettled")
        self.first["timings"]["live"]["count"] = 1
        self.assertEqual(self.activity(), "resident-deliveries")
        self.workers[1]["timings"]["restore"]["count"] = 1
        self.workers[1]["awake"] = True
        self.engine["wake"]["count"] = 1
        self.assertEqual(self.activity(), "mixed")
        self.first["timings"]["live"]["count"] = 0
        self.workers[1]["timings"]["replay"]["count"] = 1
        self.assertEqual(self.activity(), "starts")

    def test_reject_unexplained_changes_during_starts_and_sleep(self):
        self.first["timings"]["sleepSnapshot"]["count"] = 1
        self.first["timings"]["restore"]["count"] = 1
        self.engine["snapshot"]["count"] = 1
        self.engine["wake"]["count"] = 1
        self.assertEqual(self.activity(), "unsettled")
        self.first["timings"]["restore"]["count"] = 0
        self.engine["wake"]["count"] = 0
        self.first["awake"] = False
        self.first["timings"]["sleep"]["count"] = 1
        self.first["journalLength"] += 1
        self.assertEqual(self.activity(), "unsettled")

    def test_queued_and_in_progress_operations(self):
        for sample in (self.before, self.after):
            row = sample["status"]["workers"][0]
            row["pending"] = True
            self.assertEqual(self.activity(), "unsettled")
            row["pending"] = False
        self.first["journalLength"] += 1
        self.assertEqual(self.activity(), "unsettled")

    def test_missing_telemetry_and_churn_are_not_settled(self):
        del self.first["pending"]
        self.assertEqual(self.activity(), "aggregate-only")
        for endpoint_ in (self.before, self.after):
            for row in endpoint_["status"]["workers"]:
                del row["timings"]
        self.assertEqual(self.activity(), "aggregate-only")
        self.first["workerId"] = "a" * 31 + "3"
        self.assertEqual(self.activity(), "roster-changed")
        self.workers.append(self.first)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.activity()

    def test_generation_and_device_identity_are_required(self):
        for key, value in self.before["identity"].items():
            with self.subTest(field=key):
                changed = deepcopy(self.window)
                changed["after"]["identity"][key] = 12 if key == "pid" else value + "1"
                with self.assertRaises(ValueError):
                    compare_window(changed)
                del changed["after"]["identity"][key]
                with self.assertRaises(ValueError):
                    compare_window(changed)
        del self.after["serviceBytes"]["8:2"]
        with self.assertRaisesRegex(ValueError, "devices"):
            self.activity()

    def test_reject_short_interval_and_invalid_or_reset_counters(self):
        for key, value in (("monotonicNs", "4999999999"), ("sectors", "0"),
                           ("sectors", 2**58), ("serviceBytes", {"8:0": "0", "8:2": "100"})):
            with self.subTest(field=key), self.assertRaises(ValueError):
                compare_window({**self.window, "after": {**self.after, key: value}})
        self.before["status"]["timings"]["wake"]["count"] = 1
        with self.assertRaisesRegex(ValueError, "regressed"):
            self.activity()
        self.engine["wake"]["count"] = 1
        self.before["status"]["workers"][0]["timings"]["sleep"]["count"] = 1
        with self.assertRaisesRegex(ValueError, "regressed"):
            self.activity()

    def series(self):
        windows = []
        time = 10**9
        for duration in (1000, 20000, 20000, 20000):
            observed = {"durationMs": duration, "before": endpoint(), "after": endpoint()}
            observed["before"]["monotonicNs"] = str(time)
            time += duration * 1_000_000
            observed["after"]["monotonicNs"] = str(time)
            windows.append(observed)
            time += 10**8
        return windows

    def test_service_series_keeps_gaps_separate(self):
        windows = self.series()
        for window in windows[2:]:
            for sample in (window["before"], window["after"]):
                sample["sectors"] = str(2**58 + 1)
                sample["status"]["timings"]["delivery"]["count"] = 1
                sample["status"]["workers"][0]["timings"]["live"]["count"] = 1
        result = compare_series(windows)
        self.assertFalse(result["comparisonAvailable"])
        self.assertEqual(result["gaps"][1]["activity"], "resident-deliveries")
        self.assertEqual(result["gaps"][1]["volume"]["writtenBytes"], "512")
        for window in result["windows"]:
            self.assertEqual(window["activity"], "quiet")
            self.assertEqual(window["volume"]["writtenBytes"], "0")

    def test_service_series_requires_matching_telemetry(self):
        for field in ("revision", "device"):
            windows = self.series()
            for sample in (windows[-1]["before"], windows[-1]["after"]):
                sample["identity"][field] += "1"
            with self.assertRaisesRegex(ValueError, "identity changed"):
                compare_series(windows)
        windows = self.series()
        windows[-1]["before"]["monotonicNs"] = "1"
        with self.assertRaisesRegex(ValueError, "clock decreased"):
            compare_series(windows)
        with self.assertRaisesRegex(ValueError, "short control"):
            compare_series(windows[1:])

    def test_service_series_requires_a_quiet_comparison(self):
        windows = self.series()
        for sample in (windows[2]["after"], windows[3]["before"], windows[3]["after"]):
            sample["status"]["timings"]["snapshot"]["count"] = 1
            worker = sample["status"]["workers"][0]
            worker["awake"] = False
            worker["timings"]["sleepSnapshot"]["count"] = 1
            worker["timings"]["sleep"]["count"] = 1
        self.assertTrue(compare_series(windows)["comparisonAvailable"])
        for sample in (windows[1]["before"], windows[3]["after"]):
            sample["status"]["workers"][0]["pending"] = True
        self.assertFalse(compare_series(windows)["comparisonAvailable"])

    def test_recorded_service_series(self):
        report = json.loads((Path(__file__).with_name("evidence") / "service-windows.json").read_text())
        self.assertEqual(report["suite"], "service")
        self.assertNotIn("invalid", report)
        self.assertIn("/dev/vda /state ext4 rw", report["stack"])
        self.assertEqual(report["boots"], [{"action": "service", "termination": "unmounted"}])
        for key in ("worker", "kernel", "system", "boot", "peer", "controller", "init", "cli",
                    "sampler", "oracle", "device_writes", "store", "engine_timing", "supervisor", "daemon", "transport"):
            self.assertRegex(report["sha256"][key], r"^[0-9a-f]{64}$")
        results = compare_series(report["observations"])
        self.assertEqual(results, report["checks"])
        self.assertEqual(results["windows"][0]["activity"], "quiet")
        self.assertTrue(results["comparisonAvailable"])
        self.assertEqual([row["activity"] for row in results["windows"][1:]],
                         ["resident-deliveries", "sleep-snapshot", "quiet"])
        self.assertEqual(results["windows"][2]["attempts"]["snapshot"], 5)
        self.assertEqual(len(results["windows"][2]["workerChanges"]), 5)
        self.assertTrue(all(not worker["awake"]
                            for worker in report["observations"][-1]["after"]["status"]["workers"]))
