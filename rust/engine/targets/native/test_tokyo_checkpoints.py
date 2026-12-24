"""Recheck the archived Tokyo checkpoint samples without rebuilding or timing a worker."""

import json
from math import isfinite
from pathlib import Path
from statistics import median
import unittest


class TokyoCheckpointChecks:
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).with_name("evidence") / cls.packet
        cls.report = json.loads(path.read_text(encoding="utf-8"))
        cls.rows = {
            (row["payloadMiB"], row["mode"], row["workload"]): row
            for row in cls.report["rows"]
        }

    def test_provenance_and_workloads(self):
        self.assertEqual(
            self.report["provenance"]["revision"],
            self.revision,
        )
        self.assertTrue(self.report["provenance"]["sameWorkerForBothProtocols"])
        self.assertEqual(self.report["fixture"]["cyclesPerRow"], 5)
        self.assertEqual(len(self.report["rows"]), 8)
        self.assertEqual(
            self.rows.keys(),
            {(size, mode, "scalar") for size in (1, 16, 100) for mode in ("legacy", "incremental")}
            | {(size, "incremental", "idle") for size in (16, 100)},
        )

    def test_recorded_medians(self):
        cycles = self.report["fixture"]["cyclesPerRow"]
        for key, row in self.rows.items():
            for phase in ("sleepMs", "wakeMs"):
                with self.subTest(case=key, phase=phase):
                    timings = row[phase]
                    samples = timings["samples"]
                    self.assertEqual(len(samples), cycles)
                    for sample in samples:
                        self.assertTrue(isfinite(sample))
                        self.assertGreater(sample, 0)
                    self.assertEqual(timings["median"], median(samples))

    def test_scalar_protocols(self):
        cycles = self.report["fixture"]["cyclesPerRow"]
        expected_copy_bytes = {1: 11_919_360, 16: 170_434_560, 100: 1_058_119_680}
        for size, total in expected_copy_bytes.items():
            with self.subTest(payloadMiB=size):
                legacy = self.rows[size, "legacy", "scalar"]
                incremental = self.rows[size, "incremental", "scalar"]
                copies = legacy["heapCopySamples"]
                self.assertEqual(len(copies), 2 * cycles)
                self.assertEqual(legacy["heapCopies"], len(copies))
                self.assertEqual(legacy["heapHashes"], len(copies))
                self.assertEqual([copy["phase"] for copy in copies], ["snapshot", "wake"] * cycles)
                self.assertEqual({copy["bytes"] for copy in copies}, {str(legacy["imageBytes"])})
                self.assertEqual(sum(int(copy["bytes"]) for copy in copies), total)
                self.assertEqual(legacy["workerStarts"], 2 * cycles)
                self.assertEqual(legacy["snapshotRequests"], cycles)
                self.assertEqual(incremental["heapCopies"], 0)
                self.assertEqual(incremental["heapHashes"], 0)
                self.assertEqual(incremental["heapCopySamples"], [])
                self.assertEqual(incremental["workerStarts"], cycles)
                self.assertEqual(incremental["snapshotRequests"], cycles)
                for phase in ("sleepMs", "wakeMs"):
                    # Compare the archived rows without imposing a latency budget on future runs.
                    self.assertLess(incremental[phase]["median"], legacy[phase]["median"])

    def test_incremental_idle_cycles(self):
        cycles = self.report["fixture"]["cyclesPerRow"]
        for size in (16, 100):
            with self.subTest(payloadMiB=size):
                idle = self.rows[size, "incremental", "idle"]
                scalar = self.rows[size, "incremental", "scalar"]
                self.assertEqual(idle["imageBytes"], scalar["imageBytes"])
                self.assertEqual(idle["workerStarts"], cycles)
                self.assertEqual(idle["heapCopies"], 0)
                self.assertEqual(idle["heapHashes"], 0)
                self.assertEqual(idle["heapCopySamples"], [])
                self.assertEqual(idle["snapshotRequests"], 0)
                self.assertEqual(idle["metadataAndJournalWrites"], 0)
                self.assertLess(idle["sleepMs"]["median"], scalar["sleepMs"]["median"])


class TokyoCheckpointTests(TokyoCheckpointChecks, unittest.TestCase):
    packet = "tokyo-checkpoints.json"
    revision = "1b7d43d892ebe738a83a72edc70b112bd4779946"


class TokyoCheckpointRerunTests(TokyoCheckpointChecks, unittest.TestCase):
    packet = "tokyo-checkpoints-57f2953a1.json"
    revision = "57f2953a1e959f5364fb4f029c6685798964bc0e"

    def test_recorded_sparse_checkpoint(self):
        sparse = self.report["sparseCheckpoint"]
        self.assertEqual(sparse["trials"], 5)
        self.assertEqual(
            sparse["limits"],
            {
                "crankBudget": "100000000",
                "bootstrapBudget": "1000000000",
                "slotCeiling": 2_000_000,
                "chunkCeiling": 512 * 1024**2,
            },
        )
        rows = sparse["rows"]
        self.assertEqual([row["mib"] for row in rows], [16, 64, 100])
        self.assertEqual([row["publication_ms"] for row in rows], [96.33, 336.57, 547.30])
        for row, submitted in zip(rows, (17_470, 17_470, 17_472), strict=True):
            with self.subTest(payloadMiB=row["mib"]):
                self.assertEqual(row["wal_bytes"], 74_192)
                self.assertEqual(
                    row["logical_chunk_writes"],
                    {"update": {"rows": 1, "bytes": submitted}},
                )

    def test_recorded_text_delivery(self):
        result = self.report["textDelivery"]
        self.assertEqual(
            result["title"],
            "native worker decodes repeated 23000-byte text arguments at default limits",
        )
        self.assertEqual(result["exitStatus"], 0)
        self.assertEqual(result["testsPassed"], 1)
