"""Recheck first-sleep file attribution and SQLite space on saved guest data."""

from copy import deepcopy
import json
from pathlib import Path
import unittest

from service_files import verify_files


class ServiceFilesTest(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).with_name("evidence") / "service-files.json"
        self.report = json.loads(path.read_text())
        self.observations = self.report["observations"]
        self.files = self.report["files"]

    def verify(self):
        return verify_files(self.observations, self.files)

    def wal_free(self):
        wal = self.files["before"]["privateHeaps"][0]["wal"]["inode"]
        device = self.files["device"].replace(":", ",")
        marker = f"ext4_free_inode: dev {device} ino {wal} "
        index = next(i for i, row in enumerate(self.files["trace"]) if marker in row)
        return wal, device, index

    def check_capture(self, report):
        self.assertEqual(report["suite"], "service-files")
        self.assertNotIn("invalid", report)
        self.assertEqual(report["boots"], [{"action": "service-files", "termination": "unmounted"}])
        self.assertIn("/dev/vda /state ext4 rw", report["stack"])
        self.assertIn("noatime", report["stack"])
        self.assertIn("data=ordered", report["stack"])
        self.assertTrue(report["stack"].endswith(" write back"))
        for key in ("worker", "kernel", "system", "boot", "peer", "controller", "init", "cli",
                    "sampler", "oracle", "device_writes", "engine_timing", "supervisor",
                    "daemon", "transport", "store", "file_trace", "file_checker", "workspaces",
                    "evaluate_source", "inventory"):
            self.assertRegex(report["sha256"][key], r"^[0-9a-f]{64}$")

        files, observations = report["files"], report["observations"]
        self.assertIs(files["frozen"], True)
        self.assertEqual([window["durationMs"] for window in observations], [1000, 2000, 30000, 30000])
        checked = verify_files(observations, files)
        self.assertEqual(report["checks"], checked)
        sleep = checked["firstSleep"]
        self.assertEqual(sleep, 2)
        service = checked["service"]["windows"]
        workers = observations[0]["before"]["status"]["workers"]
        self.assertEqual(service[0]["activity"], "quiet")
        self.assertEqual(service[sleep]["activity"], "sleep-snapshot")
        self.assertEqual(service[sleep]["attempts"], {"wake": 0, "delivery": 0, "snapshot": len(workers)})
        self.assertTrue(any(row["activity"] == "quiet" for row in service[sleep + 1:]))
        self.assertEqual({row["workerId"] for row in files["databases"]},
                         {worker["workerId"] for worker in workers})
        pages = checked["pagesByWindow"][sleep]
        self.assertEqual(sum(row["mainPages"] for row in checked["databases"]), pages["main"])
        self.assertEqual(sum(row["walPages"] for row in checked["databases"]), pages["wal"])
        for row in checked["databases"]:
            self.assertEqual(row["fileBytes"], row["objectBytes"] + row["freeBytes"] + row["remainingBytes"])
        return checked

    def test_recorded_first_sleep_file_attribution(self):
        self.check_capture(self.report)

    def test_sleeping_size_matches_closed_file_by_worker(self):
        published = {row["workerId"]: row["bytes"] for row in self.files["databases"]}
        for edge in ("before", "after"):
            for worker in self.observations[-1][edge]["status"]["workers"]:
                worker["heapBytes"] = published[worker["workerId"]]
        self.verify()
        self.observations[-1]["before"]["status"]["workers"][0]["heapBytes"] = "1"
        with self.assertRaisesRegex(ValueError, "differs from closed file"):
            self.verify()

    def test_recorded_startup_sections_are_below_the_array_reserve_band(self):
        # Verify the scope of these two captures, not a limit on guest arrays.
        # Arrays = 6 in the shared snapshot roster. ARRY starts with a u32
        # count, then 12-byte row headers and 24-byte item records.
        for name in ("service-files.json", "service-files-inventory.json"):
            report = json.loads((Path(__file__).with_name("evidence") / name).read_text())
            for row in report["files"]["databases"]:
                with self.subTest(report=name, role=row["role"]):
                    sizes = [entry["bytes"] for entry in row["sections"] if entry["id"] == 6]
                    self.assertEqual(len(sizes), 1)
                    self.assertGreaterEqual(sizes[0], 4)
                    self.assertEqual((sizes[0] - 4) % 12, 0)
                    self.assertLess(sizes[0], 1024 * 1024)

    def test_workspace_inventory_savings(self):
        path = Path(__file__).with_name("evidence") / "service-files-inventory.json"
        baseline = self.report
        candidate = json.loads(path.read_text())
        for key in ("machine", "stack", "host", "qemu", "accel"):
            self.assertEqual(baseline[key], candidate[key], key)
        hashes, candidate_hashes = baseline["sha256"], candidate["sha256"]
        self.assertEqual(hashes.keys(), candidate_hashes.keys())
        self.assertEqual({key for key in hashes if hashes[key] != candidate_hashes[key]},
                         {"workspaces", "system"})
        first = baseline["observations"][0]["before"]["identity"]
        next_boot = candidate["observations"][0]["before"]["identity"]
        self.assertNotEqual(first["bootId"], next_boot["bootId"])
        for key in ("device", "revision"):
            self.assertEqual(first[key], next_boot[key], key)

        measurements = []
        for report in (baseline, candidate):
            checked = self.check_capture(report)
            sleep = checked["firstSleep"]
            db = next(row for row in report["files"]["databases"] if row["role"] == "workspace:default")
            status = report["observations"][sleep]["after"]["status"]
            workspace = next(row for row in status["workers"] if row["workerId"] == db["workerId"])
            self.assertFalse(workspace["awake"] or workspace["pending"])
            page_counts = checked["pagesByWindow"][sleep]
            volume = checked["service"]["windows"][sleep]["volume"]
            timings = workspace["timings"]
            measurements.append({
                "arenaBytes": db["chunks"]["totalBytes"],
                "fileBytes": int(db["bytes"]),
                "mainPages": page_counts["main"],
                "walPages": page_counts["wal"],
                "volumeBytes": int(volume["writtenBytes"]),
                "liveDeliveries": timings["live"]["count"],
                "deliveryMs": sum(timings[phase]["milliseconds"] for phase in ("init", "replay", "live")),
                "snapshotMs": sum(timings[phase]["milliseconds"] for phase in ("checkpoint", "sleepSnapshot")),
            })
        old, new = measurements
        for metric in ("arenaBytes", "fileBytes", "mainPages", "walPages", "volumeBytes"):
            with self.subTest(metric=metric):
                self.assertLess(new[metric], old[metric], measurements)
        self.assertLessEqual(new["liveDeliveries"], old["liveDeliveries"], measurements)

    def test_reused_wal_inode_is_charged_to_other_files(self):
        original = self.verify()
        wal, device, index = self.wal_free()
        trace = self.files["trace"]
        time = trace[index].split(": ", 1)[0]
        trace[index + 1:index + 1] = [
            f"{time}: ext4_allocate_inode: dev {device} ino {wal} dir 2 mode 0100600",
            f"{time}: ext4_writepages_result: dev {device} ino {wal} ret 0 pages_written 7 "
            "pages_skipped 0 sync_mode 0 writeback_index 0",
        ]
        self.files["written"] += 2
        self.files["entries"] += 2
        checked = self.verify()
        sleep = original["firstSleep"]
        self.assertEqual(checked["firstSleepPagesByInode"], original["firstSleepPagesByInode"])
        self.assertEqual(checked["pagesByWindow"][sleep], {
            **original["pagesByWindow"][sleep],
            "other": original["pagesByWindow"][sleep]["other"] + 7,
        })

    def test_missing_wal_removal_is_rejected(self):
        _, _, index = self.wal_free()
        del self.files["trace"][index]
        self.files["written"] -= 1
        self.files["entries"] -= 1
        with self.assertRaisesRegex(ValueError, "missing WAL removal|ambiguous WAL lifetime"):
            self.verify()

    def test_changed_main_inode_is_rejected(self):
        last = max(int(pair[key]["inode"]) for pair in self.files["before"]["privateHeaps"]
                   for key in ("main", "wal"))
        self.files["after"]["published"][0]["inode"] = str(last + 1)
        with self.assertRaisesRegex(ValueError, "did not preserve private inode"):
            self.verify()

    def test_duplicate_worker_mapping_is_rejected(self):
        first, second, *_ = self.files["databases"]
        second["workerId"] = first["workerId"]
        with self.assertRaisesRegex(ValueError, "worker mapping"):
            self.verify()

    def test_database_inspection_requires_a_frozen_service(self):
        self.files["frozen"] = False
        with self.assertRaisesRegex(ValueError, "service running during inspection"):
            self.verify()

    def test_wrong_traced_window_duration_is_rejected(self):
        self.observations[1]["durationMs"] = 1000
        with self.assertRaisesRegex(ValueError, "sample durations"):
            self.verify()

    def test_invalid_sqlite_object_space_is_rejected(self):
        db = self.files["databases"][0]
        original = deepcopy(db["objects"])
        for value, error in ((-4096, "invalid SQLite object space"),
                             (1, "invalid SQLite object space"),
                             (int(db["bytes"]) + 4096, "SQLite objects exceed file length")):
            with self.subTest(value=value):
                db["objects"] = deepcopy(original)
                db["objects"][0]["bytes"] = value
                with self.assertRaisesRegex(ValueError, error):
                    self.verify()

    def test_invalid_chunk_space_is_rejected(self):
        db = self.files["databases"][0]
        original = db["chunks"]
        for key, value in (
            ("totalBytes", original["totalBytes"] + 1),
            ("reusableBytes", -1),
            ("ordinaryBytes", "0"),
            ("reusableSpans", original["reusableBytes"] // 8 + 1),
            ("ordinarySpans", 0),
        ):
            with self.subTest(field=key):
                db["chunks"] = {**original, key: value}
                with self.assertRaisesRegex(ValueError, "chunk"):
                    self.verify()

    def test_trace_loss_is_rejected(self):
        self.files["written"] += 1
        with self.assertRaisesRegex(ValueError, "lost filesystem events"):
            self.verify()

    def test_wrong_trace_device_is_rejected(self):
        _, device, index = self.wal_free()
        trace = self.files["trace"]
        trace[index] = trace[index].replace(f"dev {device} ", "dev 0,0 ", 1)
        with self.assertRaisesRegex(ValueError, "wrong filesystem device"):
            self.verify()

    def test_short_trace_coverage_is_rejected(self):
        row = next(row for row in self.files["trace"] if row.endswith("tracing_mark_write: sample-end"))
        seconds, micros = row.split(": ", 1)[0].split(".")
        trace_end = int(seconds) * 1_000_000_000 + int(micros) * 1000
        self.observations[-1]["after"]["monotonicNs"] = str(trace_end + 1000)
        with self.assertRaisesRegex(ValueError, "trace does not enclose kernel samples"):
            self.verify()

    def test_page_equivalents_and_signed_residuals(self):
        checked = self.verify()
        device = self.files["device"]
        for i, (sample, pages, difference) in enumerate(zip(
            self.observations, checked["pagesByWindow"], checked["differencesByWindow"], strict=True,
        )):
            with self.subTest(window=i):
                before, after = sample["before"], sample["after"]
                service = int(after["serviceBytes"][device]) - int(before["serviceBytes"][device])
                volume = (int(after["sectors"]) - int(before["sectors"])) * 512
                bytes_ = sum(pages.values()) * self.files["pageSize"]
                self.assertEqual(difference, {
                    "resultPageBytes": bytes_,
                    "serviceMinusResultPageBytes": service - bytes_,
                    "volumeMinusResultPageBytes": volume - bytes_,
                })

        # A counter can legitimately cover fewer bytes than the result-time trace.
        sleep = checked["firstSleep"]
        sample = self.observations[sleep]
        sample["after"]["serviceBytes"][device] = sample["before"]["serviceBytes"][device]
        sample["after"]["sectors"] = sample["before"]["sectors"]
        result = self.verify()["differencesByWindow"][sleep]
        self.assertGreater(result["resultPageBytes"], 0)
        self.assertEqual(result["serviceMinusResultPageBytes"], -result["resultPageBytes"])
        self.assertEqual(result["volumeMinusResultPageBytes"], -result["resultPageBytes"])
