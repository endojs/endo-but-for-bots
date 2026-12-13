"""Exercise the block-write result checks without booting a guest."""

import unittest

from device_writes import verify_device_writes, write_regressions


def observations(*, legacy_sectors=64, incremental_sectors=8):
    rows = []
    for size in (16, 100):
        for mode, active_sectors in (("legacy", legacy_sectors),
                                     ("incremental", incremental_sectors)):
            # A new guest boots for each paired size and mode.
            sectors = writes = flushes = 0
            for workload in ("control", "idle", "resident", "clean", "scalar", "sparse"):
                active = workload in ("clean", "scalar", "sparse")
                dirty = workload in ("scalar", "sparse")
                if not active:
                    counts = (0, 0, 0, 0, 0)
                elif mode == "legacy":
                    counts = (10, 10, 10, 5, 15 if dirty else 5)
                else:
                    counts = (0, 0, 5, 5 if dirty else 0, 20 if dirty else 0)
                copies, hashes, starts, requests, state_writes = counts
                samples = []
                for _ in range(5 if active else 1):
                    # Quiet controls may still observe filesystem traffic.
                    quiet_sectors = 2 if workload == "resident" else 0
                    delta = active_sectors if active else quiet_sectors
                    samples.append({
                        "sectorsBefore": sectors,
                        "sectorsAfter": sectors + delta,
                        "writesBefore": writes,
                        "writesAfter": writes + bool(delta),
                        "flushesBefore": flushes,
                        "flushesAfter": flushes + 1,
                        "elapsedMs": 25_000 if workload in ("idle", "resident") else 0.5,
                    })
                    # Allow unmeasured work between samples and cases.
                    sectors += delta + 8
                    writes += bool(delta) + 1
                    flushes += 2
                rows.append({
                    "payloadMiB": size,
                    "mode": mode,
                    "workload": workload,
                    "imageBytes": size * 1024**2 + 4096,
                    "heapCopies": copies,
                    "heapHashes": hashes,
                    "workerStarts": starts,
                    "snapshotRequests": requests,
                    "metadataAndJournalWrites": state_writes,
                    "finalCut": 6 if dirty else 1,
                    "verifiedCounter": 6 if workload == "scalar" else 1,
                    "samples": samples,
                })
    return rows


def case(rows, workload, mode="incremental"):
    return next(row for row in rows if row["payloadMiB"] == 100
                and row["mode"] == mode and row["workload"] == workload)


class DeviceWritesTest(unittest.TestCase):
    def test_reports_raw_deltas_without_subtracting_controls(self):
        result = verify_device_writes(observations())
        self.assertEqual(len(result), 24)
        self.assertEqual(write_regressions(result), [])
        self.assertEqual(case(result, "scalar"), {
            "payloadMiB": 100, "mode": "incremental", "workload": "scalar",
            "bytesWritten": 5 * 8 * 512, "writesCompleted": 5,
            "flushesCompleted": 5, "elapsedMs": 2.5,
        })
        self.assertEqual(case(result, "resident")["bytesWritten"], 2 * 512)
        self.assertEqual(case(result, "control")["flushesCompleted"], 1)

    def test_requires_complete_case_inventory(self):
        rows = observations()
        with self.assertRaisesRegex(ValueError, "missing device-write cases"):
            verify_device_writes(rows[:-1])
        with self.assertRaisesRegex(ValueError, "duplicate case"):
            verify_device_writes(rows + [rows[0]])
        rows[0]["workload"] = "unrecognized"
        with self.assertRaisesRegex(ValueError, "unexpected device-write case"):
            verify_device_writes(rows)

    def test_requires_expected_logical_work_and_verified_state(self):
        for workload, field, invalid in (
            ("idle", "workerStarts", True),
            ("resident", "metadataAndJournalWrites", 1),
            ("clean", "heapCopies", 1),
            ("clean", "heapHashes", 1),
            ("clean", "snapshotRequests", 5),
            ("clean", "workerStarts", 4),
            ("scalar", "metadataAndJournalWrites", 0),
            ("scalar", "finalCut", 5),
            ("scalar", "verifiedCounter", 1),
            ("sparse", "snapshotRequests", 0),
            ("sparse", "verifiedCounter", 6),
            ("sparse", "imageBytes", 1),
        ):
            with self.subTest(workload=workload, field=field):
                rows = observations()
                case(rows, workload)[field] = invalid
                with self.assertRaises(ValueError):
                    verify_device_writes(rows)
        rows = observations()
        case(rows, "clean", mode="legacy")["heapCopies"] = 0
        with self.assertRaisesRegex(ValueError, "expected heapCopies=10"):
            verify_device_writes(rows)

    def test_rejects_missing_samples_and_invalid_sample_fields(self):
        rows = observations()
        case(rows, "clean")["samples"].pop()
        with self.assertRaisesRegex(ValueError, "expected 5 block counter samples"):
            verify_device_writes(rows)
        for field, invalid in (("elapsedMs", float("inf")), ("elapsedMs", False),
                               ("sectorsBefore", None), ("writesAfter", -1),
                               ("flushesAfter", 1.5)):
            with self.subTest(field=field, invalid=invalid):
                rows = observations()
                case(rows, "control")["samples"][0][field] = invalid
                with self.assertRaisesRegex(ValueError, f"invalid {field}"):
                    verify_device_writes(rows)

    def test_rejects_counters_regressing_within_or_between_samples(self):
        for index in (0, 1):
            with self.subTest(index=index):
                rows = observations()
                sample = case(rows, "clean")["samples"][index]
                sample["sectorsAfter"] = sample["sectorsBefore"] - 1
                with self.assertRaisesRegex(ValueError, "sectors counter regressed"):
                    verify_device_writes(rows)
        rows = observations()
        sample = case(rows, "clean")["samples"][1]
        sample["writesBefore"] = case(rows, "clean")["samples"][0]["writesBefore"]
        with self.assertRaisesRegex(ValueError, "writes counter regressed"):
            verify_device_writes(rows)

    def test_rejects_counter_reset_between_workloads_of_the_same_boot(self):
        rows = observations()
        sample = case(rows, "idle")["samples"][0]
        sample["flushesBefore"], sample["flushesAfter"] = (0, 1)
        with self.assertRaisesRegex(ValueError, "100 MiB incremental idle .*regressed"):
            verify_device_writes(rows)

    def test_write_sectors_need_completed_requests(self):
        rows = observations()
        sample = case(rows, "sparse")["samples"][0]
        sample["writesAfter"] = sample["writesBefore"]
        with self.assertRaisesRegex(ValueError, "inconsistent write sectors"):
            verify_device_writes(rows)

    def test_flush_only_write_is_possible_but_cannot_publish_dirty_data(self):
        rows = observations()
        sample = case(rows, "control")["samples"][0]
        sample["writesAfter"] += 1
        result = case(verify_device_writes(rows), "control")
        self.assertEqual(result["bytesWritten"], 0)
        self.assertEqual(result["writesCompleted"], 1)
        self.assertEqual(result["flushesCompleted"], 1)
        sample = case(rows, "scalar")["samples"][0]
        sample["sectorsAfter"] = sample["sectorsBefore"]
        with self.assertRaisesRegex(ValueError, "dirty checkpoint recorded no block writes"):
            verify_device_writes(rows)

    def test_requires_25_seconds_of_quiet_observation(self):
        for workload in ("idle", "resident"):
            with self.subTest(workload=workload):
                rows = observations()
                case(rows, workload)["samples"][0]["elapsedMs"] = 24_999.5
                with self.assertRaisesRegex(ValueError, "less than 25 seconds"):
                    verify_device_writes(rows)

    def test_rejects_dirty_cycles_with_no_block_writes(self):
        for mode in ("legacy", "incremental"):
            for workload in ("scalar", "sparse"):
                with self.subTest(mode=mode, workload=workload):
                    rows = observations()
                    sample = case(rows, workload, mode)["samples"][1]
                    sample["writesAfter"] = sample["writesBefore"]
                    sample["sectorsAfter"] = sample["sectorsBefore"]
                    with self.assertRaisesRegex(ValueError, "dirty checkpoint recorded no block writes"):
                        verify_device_writes(rows)

    def test_requires_strictly_fewer_active_write_bytes(self):
        for sectors in (64, 128):
            with self.subTest(sectors=sectors):
                rows = observations(incremental_sectors=sectors)
                totals = verify_device_writes(rows)
                self.assertEqual(len(totals), 24)
                self.assertEqual(len(write_regressions(totals)), 6)


if __name__ == "__main__":
    unittest.main()
