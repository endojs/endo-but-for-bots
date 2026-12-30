"""Challenge IH-RECOVERY-ARRAYS-1 with changes to individual observations."""

import json
import unittest
from pathlib import Path

from array_results import verify_arrays


class ArrayResultsTest(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).with_name("evidence") / "worker-arrays.json"
        self.report = json.loads(path.read_text())
        self.workloads = {case["name"]: case for case in self.report["workloads"]}
        self.cycle = self.workloads["populated"]["cycles"][1]

    def test_raw_observations_reproduce_the_report(self):
        self.assertEqual(verify_arrays(self.report), self.report["checks"])

    def test_reserved_worker_preserves_outputs_and_reduces_wal(self):
        # Each binary has its own pinned profile and random commit tokens.
        # Compare matched inputs and logical state, never the identities of the files.
        old = Path(__file__).with_name("evidence") / "worker-arrays-before.json"
        baseline = json.loads(old.read_text())
        self.assertEqual(verify_arrays(baseline), baseline["checks"])
        self.assertNotEqual(baseline["workerSha256"], self.report["workerSha256"])
        for key in ("bootSha256", "limits"):
            self.assertEqual(self.report[key], baseline[key])
        for before in baseline["workloads"]:
            after = self.workloads[before["name"]]
            for key in ("meterHex", "arraySha256", "cut", "outboundBase"):
                self.assertEqual(before["seed"][key], after["seed"][key])
            for a, b in zip(before["cycles"], after["cycles"]):
                self.assertEqual(a["inbound"], b["inbound"])
                self.assertEqual(a["live"], b["live"])
                for key in ("meterHex", "arraySha256", "retainedOffset", "arrayUpdateBytes"):
                    self.assertEqual(a["resident"][key], b["resident"][key])
                if before["name"] == "alternating":
                    self.assertLess(b["replay"]["checkpoint"]["walBytes"],
                                    a["replay"]["checkpoint"]["walBytes"])

    def test_duplicate_case(self):
        self.report["workloads"].append(self.workloads["empty"])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            verify_arrays(self.report)

    def test_missing_empty_delivery(self):
        self.workloads["alternating"]["cycles"].pop(2)
        with self.assertRaisesRegex(ValueError, "wrong workload"):
            verify_arrays(self.report)

    def test_numbered_replay(self):
        self.cycle["replay"]["outbound"].reverse()
        with self.assertRaisesRegex(ValueError, "replay frames"):
            verify_arrays(self.report)

    def test_number_gap_shared_by_both_runs(self):
        for lane in ("live", "replay"):
            self.cycle[lane]["outbound"][0]["sequenceNumber"] += 1
        with self.assertRaisesRegex(ValueError, "noncontiguous"):
            verify_arrays(self.report)

    def test_resident_order(self):
        self.cycle["resident"]["outbound"].reverse()
        with self.assertRaisesRegex(ValueError, "resident frame"):
            verify_arrays(self.report)

    def test_checkpoint_on_empty_delivery_must_advance(self):
        case = self.workloads["empty"]
        case["cycles"][0]["replay"]["checkpoint"]["token"] = case["seed"]["token"]
        with self.assertRaisesRegex(ValueError, "checkpoint position"):
            verify_arrays(self.report)

    def test_mismatched_meter_window_with_same_index(self):
        state = self.cycle["resident"]
        raw = bytearray.fromhex(state["meterHex"])
        raw[23] ^= 1
        state["meterHex"] = raw.hex()
        with self.assertRaisesRegex(ValueError, "meter mismatch"):
            verify_arrays(self.report)

    def test_new_row_contents_at_same_length(self):
        row = self.cycle["resident"]
        row["retainedSha256"] = "00" * 32
        with self.assertRaisesRegex(ValueError, "retained row"):
            verify_arrays(self.report)

    def test_update_count_must_agree_with_saved_bytes(self):
        self.cycle["resident"]["arrayUpdateBytes"] += 1
        with self.assertRaisesRegex(ValueError, "incorrect array update"):
            verify_arrays(self.report)

    def test_missing_wal_measurement(self):
        self.cycle["replay"]["checkpoint"]["walBytes"] = 0
        with self.assertRaisesRegex(ValueError, "missing WAL"):
            verify_arrays(self.report)
