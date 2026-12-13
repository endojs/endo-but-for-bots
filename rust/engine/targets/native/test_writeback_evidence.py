"""Replay the surviving-file and short append observations without a guest or a worker."""

import json
from pathlib import Path
import unittest

from power_oracle import verify_short_appends, verify_writeback


class WritebackEvidenceTest(unittest.TestCase):
    def check_report(self, suite, actions, cuts):
        path = Path(__file__).with_name("evidence") / f"virtual-power-{suite}.json"
        report = json.loads(path.read_text())
        self.assertEqual(report["suite"], suite)
        self.assertNotIn("invalid", report)
        self.assertIn("/dev/vda /state ext4 rw", report["stack"])
        self.assertIn("data=ordered", report["stack"])
        self.assertIn("guest flushes enabled", report["machine"])
        self.assertEqual(report["boots"], [
            {"action": action, "termination": "SIGKILL" if action in cuts else "unmounted"}
            for action in actions
        ])
        for key in ("worker", "boot", "peer", "kernel", "system", "controller",
                    "oracle", "init", "driver", "daemon_fixture"):
            self.assertRegex(report["sha256"][key], r"^[0-9a-f]{64}$")
        return report

    def test_recorded_writeback_survivors(self):
        actions = [
            "first-seed", "first-rename", "read", "read",
            "effect-seed", "effect-control", "failed-destination-append",
            "effect-recovery-sync", "effect-read", "effect-read",
        ]
        cuts = {"first-rename", "failed-destination-append", "effect-recovery-sync"}
        report = self.check_report("writeback", actions, cuts)
        self.assertEqual(verify_writeback(report["observations"]), report["checks"])

    def test_recorded_short_append_repair(self):
        actions = ["effect-seed", "effect-control"]
        for phase in ("effect-no-newline", "effect-partial"):
            actions.extend([phase, "effect-repair-rename", "effect-read", "effect-read"])
        cuts = {"effect-no-newline", "effect-partial", "effect-repair-rename"}
        report = self.check_report("short-append", actions, cuts)
        self.assertEqual(verify_short_appends(report["observations"]), report["checks"])
