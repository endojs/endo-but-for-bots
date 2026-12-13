"""Replay the two surviving-file observations without a guest or a worker."""

import json
from pathlib import Path
import unittest

from power_oracle import verify_writeback


class WritebackEvidenceTest(unittest.TestCase):
    def test_recorded_writeback_survivors(self):
        path = Path(__file__).with_name("evidence") / "virtual-power-writeback.json"
        report = json.loads(path.read_text())
        self.assertEqual(report["suite"], "writeback")
        self.assertNotIn("invalid", report)
        self.assertIn("/dev/vda /state ext4 rw", report["stack"])
        self.assertIn("data=ordered", report["stack"])
        self.assertIn("guest flushes enabled", report["machine"])
        actions = [
            "first-seed", "first-rename", "read", "read",
            "effect-seed", "effect-control", "failed-destination-append",
            "effect-recovery-sync", "effect-read", "effect-read",
        ]
        cuts = {"first-rename", "failed-destination-append", "effect-recovery-sync"}
        self.assertEqual(report["boots"], [
            {"action": action, "termination": "SIGKILL" if action in cuts else "unmounted"}
            for action in actions
        ])
        for key in ("worker", "boot", "peer", "kernel", "system", "controller",
                    "oracle", "init", "driver", "daemon_fixture"):
            self.assertRegex(report["sha256"][key], r"^[0-9a-f]{64}$")
        self.assertEqual(verify_writeback(report["observations"]), report["checks"])
