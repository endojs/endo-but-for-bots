"""Recheck the guest kernel trace and the selected checkpoint without QEMU."""

import json
from pathlib import Path
import re
import unittest

from power_oracle import verify_flushes


class FlushEvidenceTest(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).with_name("evidence") / "virtual-power-flush.json"
        self.report = json.loads(path.read_text())
        self.observations = self.report["observations"]
        self.pending = self.observations["wal-inflight"]["interrupted"]["pending"]

    def test_recorded_flushes(self):
        report = self.report
        self.assertEqual(report["suite"], "flush")
        self.assertNotIn("invalid", report)
        self.assertIn("/dev/vda /state ext4 rw", report["stack"])
        self.assertIn("data=ordered", report["stack"])
        self.assertTrue(report["stack"].endswith(" write back"))
        self.assertIn("guest flushes enabled", report["machine"])
        for key in ("worker", "boot", "peer", "kernel", "system", "controller", "probe",
                    "gate", "witness", "guest_witness", "oracle", "init", "driver", "daemon_fixture"):
            self.assertRegex(report["sha256"][key], r"^[0-9a-f]{64}$")
        actions = ["seed"]
        for phase in ("wal-released", "wal-inflight"):
            actions.extend([phase, "checkpoint-recovery", "read", "read"])
        self.assertEqual(report["boots"], [
            {"action": action, "termination": "unmounted" if action in ("seed", "read") else "SIGKILL"}
            for action in actions
        ])
        checks = verify_flushes(self.observations)
        self.assertEqual(report["checks"], checks)
        self.assertEqual(checks["wal-released"]["selected"], "successor")
        self.assertEqual(checks["wal-released"]["replayed_inputs"], [0, 0])
        # Specific observed outcome. The general oracle permits either intact token.
        self.assertEqual(checks["wal-inflight"]["selected"], "predecessor")
        self.assertEqual(checks["wal-inflight"]["replayed_inputs"], [2, 0])

    def test_wrong_blocked_thread_or_wal(self):
        for key, value in (
            ("pid", 1), ("tid", 1), ("fd", 40), ("wal", "/state/other-wal"),
            ("device", "254:1"), ("inode", "1"), ("state", "R"),
            ("syscallRaw", "0 0x5"), ("wchan", "0"), ("stack", []),
        ):
            with self.subTest(key=key):
                original = self.pending[key]
                self.pending[key] = value
                with self.assertRaises(ValueError):
                    verify_flushes(self.observations)
                self.pending[key] = original

    def test_unrelated_or_completed_request(self):
        trace = self.pending["trace"]
        issue = next(line for line in trace if "block_rq_issue:" in line and " FF " in line)
        bio = next(line for line in trace if "block_bio_queue:" in line and " FWFSM " in line)
        for label, rows in (
            ("unmatched transaction", [re.sub(r"transaction=\d+", "transaction=0", line)
                                       for line in trace]),
            ("missing device request", [line for line in trace if line != issue]),
            ("another journal thread", [re.sub(r"-\d+\s+\[", "-1 [", line) if line == bio else line
                                        for line in trace]),
            ("ambiguous preflush", [row for line in trace for row in ([bio, bio] if line == bio else [line])]),
            ("duplicate request", [*trace, issue]),
            ("completed request", [*trace, issue.replace("block_rq_issue", "block_rq_complete")]),
            ("completed sync", [*trace, issue.replace("block_rq_issue", "sys_exit_fsync")]),
            ("completed transaction", [*trace, issue.replace("block_rq_issue", "jbd2_end_commit")]),
            ("reversed", list(reversed(trace))),
        ):
            with self.subTest(case=label):
                self.pending["trace"] = rows
                with self.assertRaises(ValueError):
                    verify_flushes(self.observations)
