"""Check independent volume and host counters for supervisor status calls."""

import json
from pathlib import Path
import unittest

from status_writes import verify_status_writes


class StatusWritesTest(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).with_name("evidence") / "status-writes.json"
        self.report = json.loads(path.read_text())
        self.data = self.report["observation"]
        self.samples = self.data["samples"]

    def test_status_connections(self):
        self.assertNotIn("invalid", self.report)
        self.assertEqual(self.report["suite"], "status-writes")
        self.assertEqual(self.report["boots"], [{"action": "status-writes", "termination": "unmounted"}])
        for key in ("worker", "system", "kernel", "init", "controller", "counter", "status_driver",
                    "supervisor", "control", "adapter", "sync_files", "hub", "hub_state",
                    "store", "status_checker", "boot", "peer"):
            self.assertRegex(self.report["sha256"][key], r"^[0-9a-f]{64}$")
        checks = verify_status_writes(self.data)
        self.assertEqual(checks, self.report["checks"])
        for workload in ("shared", "fresh"):
            selected = [s for s in self.samples if s["workload"] == workload]
            totals = checks["totals"][workload]
            self.assertEqual(sum(s["calls"] for s in selected), 8)
            self.assertEqual(totals["hubWrites"], sum(s["hub"]["writes"] for s in selected))
            self.assertEqual(totals["hubBytes"], sum(s["hub"]["bytes"] for s in selected))
            sectors = sum(s["sectorsAfter"] - s["sectorsBefore"] for s in selected)
            self.assertEqual(totals["bytesWritten"], 512 * sectors)
        # The two orders in this recording both support connection reuse.
        for fresh, shared in ((1, 2), (4, 3)):
            for metric in ("hubWrites", "endpointWrites", "bytesWritten"):
                self.assertGreater(checks["trials"][fresh][metric], checks["trials"][shared][metric])
        for key, delta in checks["freshMinusShared"].items():
            self.assertEqual(delta, checks["totals"]["fresh"][key] - checks["totals"]["shared"][key])

    def test_repeat_on_final_sampler(self):
        path = Path(__file__).with_name("evidence") / "status-writes-repeat.json"
        repeat = json.loads(path.read_text())
        self.assertNotIn("invalid", repeat)
        for key in ("suite", "boots", "stack", "machine", "accel", "host", "qemu"):
            self.assertEqual(repeat[key], self.report[key], key)
        shared = json.loads(path.with_name("service-size-shared.json").read_text())
        self.assertEqual(repeat["sha256"]["sampler"], shared["sha256"]["sampler"])
        self.assertEqual(repeat["sha256"].keys(), self.report["sha256"].keys())
        for key, value in repeat["sha256"].items():
            if key not in ("system", "sampler", "status_driver"):
                self.assertEqual(value, self.report["sha256"][key], key)
        checks = verify_status_writes(repeat["observation"])
        self.assertEqual(checks, repeat["checks"])
        for fresh, shared_index in ((1, 2), (4, 3)):
            for metric in ("hubWrites", "endpointWrites", "bytesWritten"):
                self.assertGreater(checks["trials"][fresh][metric], checks["trials"][shared_index][metric])

    def test_host_fallback(self):
        self.data["nativeAdapter"] = False
        with self.assertRaisesRegex(ValueError, "native control"):
            verify_status_writes(self.data)

    def test_no_extra_connections(self):
        self.samples[2]["connections"] = 4
        with self.assertRaisesRegex(ValueError, "expected shared"):
            verify_status_writes(self.data)

    def test_missing_control(self):
        self.samples.pop()
        with self.assertRaisesRegex(ValueError, "controls"):
            verify_status_writes(self.data)

    def test_no_mixed_worker_activity(self):
        self.samples[2]["journal"] = {"writes": 1, "bytes": 30}
        with self.assertRaisesRegex(ValueError, "unexpected journal"):
            verify_status_writes(self.data)

    def test_gap_writes(self):
        self.data["gap"]["hub"] = {"writes": 1, "bytes": 42}
        with self.assertRaisesRegex(ValueError, "unexpected hub"):
            verify_status_writes(self.data)

    def test_counter_reset(self):
        self.samples[-1]["sectorsBefore"] = 0
        with self.assertRaisesRegex(ValueError, "regressed"):
            verify_status_writes(self.data)

    def test_unattributed_hub_bytes(self):
        self.samples[1]["hub"] = {"writes": 0, "bytes": 20}
        with self.assertRaisesRegex(ValueError, "inconsistent hub"):
            verify_status_writes(self.data)
