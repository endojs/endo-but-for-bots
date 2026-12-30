"""Check the passive array comparison with synthetic captures."""

from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import unittest

from workspace_arrays import verify_arrays


def digest(raw):
    return sha256(raw).hexdigest()


def capture(worker, status, rows, reserve=0):
    """Build representative row observations from compact synthetic payloads."""
    data = bytearray(len(rows).to_bytes(4, "big"))
    entries = []
    for owner, length, marker in rows:
        items = (length - 12) // 24
        header = b"".join(n.to_bytes(4, "big") for n in (owner, items, items))
        raw = header + b"".join(
            index.to_bytes(4, "big") + bytes([marker]) * 20
            for index in range(items)
        )
        entries.append([owner, len(data), len(raw), digest(raw)])
        data.extend(raw)
    cut = status["journalLength"]
    return {
        "workerId": worker,
        "refSha256": digest(b"workspace ref"),
        "tokenSha256": digest(bytes([cut])),
        "cut": cut,
        "heapBytes": status["heapBytes"],
        "arrayBytes": len(data),
        "arraySha256": digest(data),
        "reserveBytes": reserve,
        "rows": entries,
    }


class WorkspaceArraysTest(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).resolve().with_name("evidence") / "service-size.json"
        report = json.loads(path.read_text())
        self.observations = report["observations"]
        self.worker = report["checks"]["workerId"]
        self.captures = [
            capture(self.worker, self.status(0, "after"),
                    [(1, 12, 0), (2, 36, 1), (3, 36, 2), (4, 12, 0), (8, 12, 0)]),
            capture(self.worker, self.status(3, "before"),
                    [(1, 12, 0), (2, 12, 0), (3, 36, 2), (6, 60, 3), (8, 12, 0)]),
        ]

    def status(self, window, edge):
        rows = self.observations[window][edge]["status"]["workers"]
        return next(row for row in rows if row["workerId"] == self.worker)

    def verify(self):
        return verify_arrays(self.observations, self.captures)

    def test_compare_moved_same_changed_missing_added(self):
        result = self.verify()
        self.assertEqual(result["unchangedSameOffset"], {"rows": 1, "bytes": 12})
        self.assertEqual(result["unchangedMoved"], {"rows": 2, "bytes": 48})
        self.assertEqual(result["changed"], {"rows": 1, "beforeBytes": 36, "afterBytes": 12})
        self.assertEqual(result["missing"], {"rows": 1, "bytes": 12})
        self.assertEqual(result["added"], {"rows": 1, "bytes": 60})
        self.assertEqual(result["shifts"], [
            {"shiftBytes": -24, "rows": 1, "bytes": 36},
            {"shiftBytes": 24, "rows": 1, "bytes": 12},
        ])
        self.assertEqual(result["reserveBandSections"], 0)
        self.assertTrue(result["actualWrites"]["windows"][2]["serviceWriteBytes"])

    def test_same_payload_may_have_new_token(self):
        after = self.captures[1]
        for key in ("arrayBytes", "arraySha256", "rows"):
            after[key] = deepcopy(self.captures[0][key])
        result = self.verify()
        self.assertEqual(result["unchangedSameOffset"], {"rows": 5, "bytes": 108})
        self.assertEqual(result["shifts"], [])

    def test_reserve_band_and_observed_reserve(self):
        # Synthetic size-only replacement: the capture emitter verifies raw bytes.
        after = self.captures[1]
        after["rows"] = [[42, 4, 12 + 24 * 43691, digest(b"large row")]]
        after["arrayBytes"] = 4 + after["rows"][0][2]
        after["reserveBytes"] = 4096
        result = self.verify()
        self.assertEqual(result["reserveBandSections"], 1)
        self.assertEqual(result["checkpoints"][1]["reserveBytes"], 4096)

    def test_reject_wrong_workspace_or_checkpoint(self):
        original = deepcopy(self.captures)
        changes = [
            ("workerId", "f" * 32, "measured workspace"),
            ("refSha256", "f" * 64, "reference changed"),
            ("tokenSha256", original[0]["tokenSha256"], "token did not change"),
            ("cut", original[1]["cut"] - 1, "settled journal position"),
            ("heapBytes", "16777216", "closed workspace size"),
            ("reserveBytes", True, "invalid array or reserve length"),
        ]
        for key, value, error in changes:
            with self.subTest(key=key):
                self.captures = deepcopy(original)
                self.captures[1][key] = value
                with self.assertRaisesRegex(ValueError, error):
                    self.verify()

    def test_reject_worker_status_change_in_gap(self):
        self.status(1, "before")["unexpectedStatusField"] = True
        with self.assertRaisesRegex(ValueError, "unchanged across the capture"):
            self.verify()

    def test_reject_pending_snapshot(self):
        for window, edge in [(2, "after"), (3, "before"), (3, "after")]:
            self.status(window, edge)["pendingSnapshot"] = {"cut": self.captures[1]["cut"]}
        with self.assertRaisesRegex(ValueError, "closed and unchanged"):
            self.verify()

    def test_reject_invalid_row_framing(self):
        original = deepcopy(self.captures)
        changes = [
            (1, 0, 1, "ascending u32"),
            (0, 0, True, "ascending u32"),
            (0, 1, 5, "contiguous"),
            (0, 2, 13, "encoded array row length"),
            (0, 3, "NOT A DIGEST", "array row digest"),
        ]
        for index, field, value, error in changes:
            with self.subTest(field=field, value=value):
                self.captures = deepcopy(original)
                self.captures[1]["rows"][index][field] = value
                with self.assertRaisesRegex(ValueError, error):
                    self.verify()
        self.captures = deepcopy(original)
        self.captures[1]["rows"].pop()
        with self.assertRaisesRegex(ValueError, "do not cover"):
            self.verify()

    def test_reject_contradictory_digests(self):
        original = deepcopy(self.captures)
        self.captures[1]["arraySha256"] = self.captures[0]["arraySha256"]
        with self.assertRaisesRegex(ValueError, "section digests disagree"):
            self.verify()
        self.captures = original
        self.captures[1]["rows"][1][3] = self.captures[0]["rows"][1][3]
        with self.assertRaisesRegex(ValueError, "digest reused"):
            self.verify()

    def test_empty_section(self):
        self.captures[0] = capture(self.worker, self.status(0, "after"), [])
        result = self.verify()
        self.assertEqual(result["checkpoints"][0]["rowCount"], 0)
        self.assertEqual(result["added"], {"rows": 5, "bytes": 132})
        self.captures[0]["arraySha256"] = "f" * 64
        with self.assertRaisesRegex(ValueError, "empty array section digest"):
            self.verify()

    def test_recorded_inventory_edit(self):
        path = Path(__file__).with_name("evidence") / "workspace-arrays.json"
        report = json.loads(path.read_text())
        self.assertEqual(report["suite"], "workspace-arrays")
        self.assertNotIn("invalid", report)
        self.assertEqual(report["restored"], 42)
        self.assertEqual(report["boots"], [{"action": "workspace-arrays", "termination": "unmounted"}])
        for key in ("kernel", "system", "worker", "controller", "init", "cli", "boot", "peer",
                    "workspace_reader", "workspace_checker", "size_checker", "oracle", "sampler",
                    "workspaces", "inventory", "engine", "transport", "store", "supervisor"):
            self.assertRegex(report["sha256"][key], r"^[0-9a-f]{64}$")
        checks = verify_arrays(report["observations"], report["captures"])
        self.assertEqual(report["checks"], checks)
        stable = checks["unchangedSameOffset"]
        moved = checks["unchangedMoved"]
        self.assertEqual(sum(item["bytes"] for item in checks["shifts"]), moved["bytes"])
        for index, (category, field) in enumerate([("missing", "beforeBytes"), ("added", "afterBytes")]):
            checkpoint = checks["checkpoints"][index]
            self.assertEqual(checkpoint["rowCount"], stable["rows"] + moved["rows"]
                             + checks["changed"]["rows"] + checks[category]["rows"])
            self.assertEqual(checkpoint["arrayBytes"], 4 + stable["bytes"] + moved["bytes"]
                             + checks["changed"][field] + checks[category]["bytes"])
