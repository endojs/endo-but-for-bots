"""Check the one-request timing trial and reject ambiguous captures."""

import json
from pathlib import Path
import unittest

from service_sizes import verify_sizes


class ServiceSizesTest(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).with_name("evidence") / "service-size.json"
        self.report = json.loads(path.read_text())
        self.windows = self.report["observations"]
        self.worker = self.report["checks"]["workerId"]

    def row(self, window, edge):
        rows = self.windows[window][edge]["status"]["workers"]
        return next(r for r in rows if r["workerId"] == self.worker)

    def test_recompute_recorded_trial(self):
        self.assertEqual(self.report["suite"], "service-size")
        self.assertNotIn("invalid", self.report)
        self.assertEqual(self.report["boots"], [{"action": "service-size", "termination": "unmounted"}])
        self.assertIn("/dev/vda /state ext4 rw", self.report["stack"])
        self.assertIn("noatime", self.report["stack"])
        for key in ("worker", "kernel", "system", "boot", "peer", "controller", "init", "cli",
                    "sampler", "oracle", "device_writes", "engine_timing", "supervisor", "engine",
                    "daemon", "transport", "store", "size_checker", "workspaces", "evaluate_source"):
            self.assertRegex(self.report["sha256"][key], r"^[0-9a-f]{64}$")
        checks = verify_sizes(self.windows)
        self.assertEqual(checks, self.report["checks"])
        for i, phase, edge in [(1, "restore", "before"), (2, "sleep", "after")]:
            paired = checks["windows"][i]["workerHeapTimings"][self.worker][phase]
            self.assertEqual(paired["heapBytes"], self.row(i, edge)["heapBytes"])
            elapsed = [self.row(i, side)["timings"][phase]["milliseconds"]
                       for side in ("before", "after")]
            self.assertEqual(paired["milliseconds"], elapsed[1] - elapsed[0])

    def test_shared_connection_capture(self):
        path = Path(__file__).with_name("evidence") / "service-size-shared.json"
        shared = json.loads(path.read_text())
        self.assertNotIn("invalid", shared)
        for key in ("suite", "boots", "stack", "machine", "accel", "host", "qemu"):
            self.assertEqual(shared[key], self.report[key], key)
        # The second controller and guest init also contain the new status
        # workload. The service, release worker and comparison are identical.
        expected = self.report["sha256"]
        self.assertEqual(expected.keys(), shared["sha256"].keys())
        for key, value in shared["sha256"].items():
            self.assertRegex(value, r"^[0-9a-f]{64}$")
            if key not in ("system", "controller", "init", "sampler"):
                self.assertEqual(value, expected[key], key)
        self.assertNotEqual(shared["sha256"]["sampler"], expected["sampler"])
        checks = verify_sizes(shared["observations"])
        self.assertEqual(shared["checks"], checks)
        for group in ("windows", "gaps"):
            for old, new in zip(self.report["checks"][group], checks[group], strict=True):
                self.assertEqual(old["activity"], new["activity"])
                self.assertEqual(old["attempts"], new["attempts"])

    def test_reject_misattributed_live_delivery(self):
        for i, edge in [(1, "after"), (2, "before"), (2, "after"), (3, "before"), (3, "after")]:
            counters = self.row(i, edge)["timings"]
            counters["replay"] = self.row(1, "before")["timings"]["replay"]
            counters["live"]["count"] += 1
        with self.assertRaisesRegex(ValueError, "journal replay"):
            verify_sizes(self.windows)

    def test_changed_size_in_control(self):
        self.row(0, "after")["heapBytes"] = "1"
        with self.assertRaisesRegex(ValueError, "changed published size"):
            verify_sizes(self.windows)

    def test_missing_post_sleep_size(self):
        del self.row(2, "after")["heapBytes"]
        with self.assertRaisesRegex(ValueError, "sleep timing"):
            verify_sizes(self.windows)

    def test_reject_other_worker(self):
        self.row(1, "after")["workerId"] = "f" * 32
        with self.assertRaises(ValueError):
            verify_sizes(self.windows)

    def test_reject_restart_between_windows(self):
        for edge in ("before", "after"):
            self.windows[3][edge]["identity"]["pid"] += 1
        with self.assertRaisesRegex(ValueError, "generation"):
            verify_sizes(self.windows)

    def test_check_counters_in_gaps(self):
        self.windows[2]["before"]["sectors"] = "0"
        with self.assertRaisesRegex(ValueError, "sectors decreased"):
            verify_sizes(self.windows)

    def test_reject_reordered_controls(self):
        self.windows.reverse()
        with self.assertRaisesRegex(ValueError, "expected control"):
            verify_sizes(self.windows)
