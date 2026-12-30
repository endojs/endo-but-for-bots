"""Recheck the paired wake reports without using latency as a CI threshold."""

import json
from pathlib import Path
from statistics import median
import unittest

from measure_object_wake import BUILDS, COUNT, FIELDS, SHAPES, check_probe_controls
from recovery import verify_queries


class ObjectWakeTests(unittest.TestCase):
    def test_file_reads_alone_do_not_establish_sql_counts(self):
        with self.assertRaisesRegex(ValueError, "missing file or SQL"):
            check_probe_controls({"ready": {"calls": 1, "requested_bytes": 4096,
                                             "queries": {"manifest": 0, "slot_pages": 0}}})

    def test_paired_observations(self):
        for name in ("object-wake", "object-wake-repeat"):
            with self.subTest(report=name):
                report = json.loads((Path(__file__).parent / "evidence" / f"{name}.json").read_text())
                self.assertEqual(report["objects_per_shape"], COUNT)
                self.assertEqual(report["shapes"].keys(), SHAPES.keys())
                hashes = [report[key][build] for key in ("worker_sha256", "probe_sha256")
                          for build in BUILDS]
                self.assertEqual(len(set(hashes)), 4)
                for row in report["shapes"].values():
                    before, after = [row["probes"][build] for build in BUILDS]
                    for phases in (before, after):
                        check_probe_controls(phases)
                        self.assertEqual(set(phases), {"ready", "marker", "close"})
                    verify_queries(after)
                    for phase, original in before.items():
                        observed = after[phase]
                        for field in ("calls", "requested_bytes"):
                            self.assertEqual(original[field], observed[field])
                        for table in ("slot_pages", "chunk_exts", "free_segs"):
                            self.assertEqual(original["queries"][table], observed["queries"][table])
                    for phases, count in ((before, 1185), (after, 4)):
                        self.assertEqual(sum(p["queries"]["manifest"] for p in phases.values()), count)
                    self.assertEqual(len(row["pairs"]), 20)
                    for i, pair in enumerate(row["pairs"]):
                        self.assertEqual(tuple(r["build"] for r in pair), BUILDS[::-1] if i % 2 else BUILDS)
                        for sample in pair:
                            self.assertGreater(sample["ready_ms"], 0)
                            self.assertGreater(sample["first_reply_ms"], sample["ready_ms"])
                    for build in BUILDS:
                        samples = [r for pair in row["pairs"] for r in pair if r["build"] == build]
                        summary = row["summary"][build]
                        self.assertEqual(summary["sample_count"], len(samples))
                        for field in FIELDS:
                            self.assertEqual(summary[field], median(r[field] for r in samples))
