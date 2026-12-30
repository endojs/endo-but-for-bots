"""Replay the surviving-file and short append observations without a guest or a worker."""

import json
from pathlib import Path
import unittest

from power_oracle import (
    verify_partial_fold, verify_repair_writeback, verify_short_appends, verify_writeback,
)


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

    def test_recorded_partial_fold(self):
        phase = "published-partial-fold"
        report = self.check_report("partial-fold", ["fold-seed", phase, "read", "read"], {phase})
        self.assertRegex(report["sha256"]["probe"], r"^[0-9a-f]{64}$")
        self.assertEqual(verify_partial_fold(**report["observations"]), report["checks"])

    def test_recorded_writeback_survivors(self):
        actions = [
            "first-seed", "first-rename", "read", "read",
            "effect-seed", "effect-control", "failed-destination-append",
            "effect-recovery-sync", "effect-read", "effect-read",
        ]
        cuts = {"first-rename", "failed-destination-append", "effect-recovery-sync"}
        report = self.check_report("writeback", actions, cuts)
        self.assertEqual(verify_writeback(report["observations"]), report["checks"])

    def short_append_report(self, suite):
        actions = ["effect-seed", "effect-control"]
        for phase in ("effect-no-newline", "effect-partial"):
            actions.extend([phase, "effect-repair-rename", "effect-read", "effect-read"])
        cuts = {"effect-no-newline", "effect-partial", "effect-repair-rename"}
        return self.check_report(suite, actions, cuts)

    def test_recorded_short_append_repair(self):
        report = self.short_append_report("short-append")
        self.assertEqual(verify_short_appends(report["observations"]), report["checks"])

    def test_recorded_repair_writeback(self):
        report = self.short_append_report("repair-writeback")
        checks = verify_repair_writeback(report["observations"])
        self.assertEqual(checks, report["checks"])

        # The recorded pair covers both allowed remount outcomes. A fresh
        # immediate run may legitimately see either one.
        immediate = self.short_append_report("short-append")
        for key in ("stack", "machine", "accel", "qemu", "boots"):
            self.assertEqual(report[key], immediate[key], key)
        for key, digest in report["sha256"].items():
            if key != "system":  # Fresh root image and filesystem UUID per suite.
                self.assertEqual(digest, immediate["sha256"][key], key)
        old = verify_short_appends(immediate["observations"])
        for phase, result in checks.items():
            with self.subTest(phase=phase):
                self.assertFalse(old[phase]["repair_survived"])
                self.assertTrue(result["repair_survived"])
                self.assertEqual(result["second_remount_journal_sha256"], result["repaired_journal_sha256"])
                self.assertNotEqual(result["second_remount_journal_sha256"], result["short_journal_sha256"])
                self.assertGreaterEqual(result["repair_writeback"]["elapsedMs"], 45_000)
