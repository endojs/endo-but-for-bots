"""Check the first-publication counters without compiling an experimental worker."""

from hashlib import sha256
import json
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
import unittest

from measure_first_publication import SIZE, compare_probes, count_io, publish_closed
from power_oracle import PUBLICATION_CUTS, verify_publication_power, verify_writeback
from publication_recovery import HOST_CASES, WORKER_CASES
from service_files import measure_files, verify_files

NATIVE = Path(__file__).resolve().parent
RELEASE = b"main\tunlock\t0\t0\nmain\tclose\t0\t0\n"
WRITES = b"main\twrite\t4096\t0\nmain\tsync\t0\t0\nmain\tlock\t4\t0\n"


class FirstPublicationTest(unittest.TestCase):
    def test_recorded_comparison(self):
        data = json.loads((NATIVE / "evidence/first-publication.json").read_text())
        self.assertEqual(data["array_bytes"], SIZE)
        self.assertEqual(len(set(data["worker_sha256"].values())), 4)
        for path in ("experiments/publication-io.c", "experiments/first-publication.patch",
                     "measure_first_publication.py"):
            self.assertEqual(data["fixture_sha256"][path], sha256((NATIVE / path).read_bytes()).hexdigest())
        io = data["io"]
        compare_probes(io["control"], io["alternative"])
        cadence = data["cadence"]["checkpoint"]
        self.assertGreater(cadence["wal"]["writes"], 0)
        self.assertEqual(cadence["journal"]["writes"], 0)
        self.assertEqual(len(data["samples"]), 10)
        for name, size, syncs in (("control", 34_137_408, 3), ("alternative", 17_172_720, 15)):
            closing = io[name]["checkpoint"]
            kinds = ("main", "wal", "journal", "other")
            self.assertEqual(sum(closing[k]["bytes"] for k in kinds), size)
            self.assertEqual(sum(closing[k]["syncs"] for k in kinds), syncs)
            for key in ("boot_ms", "publication_ms", "wake_ms", "delivery_ms"):
                samples = [pair[name][key] for pair in data["samples"]]
                self.assertGreater(min(samples), 0)
                self.assertEqual(data["medians"][name][key], median(samples))

    def test_refuse_failed_missing_or_unlocked_io(self):
        good = WRITES + RELEASE
        self.assertEqual(count_io(good, closing=True)["main"]["bytes"], 4096)
        for records in (b"", good[:-1], WRITES, good.replace(b"sync\t0\t0", b"sync\t0\t10"),
                        b"main\tunlock\t1\t0\n" + good, WRITES + RELEASE + WRITES,
                        WRITES + b"main\tunlock\t0\t0\n" + good):
            with self.subTest(records=records), self.assertRaises(ValueError):
                count_io(records, closing=True)

    def test_sidecar_blocks_rename(self):
        with TemporaryDirectory() as directory:
            private = Path(directory) / "private"
            heap = Path(directory) / "heap"
            private.touch()
            for suffix in ("-wal", "-shm", "-journal"):
                sidecar = Path(str(private) + suffix)
                sidecar.symlink_to("missing")
                with self.assertRaisesRegex(ValueError, "unexpected sidecar"):
                    publish_closed(private, heap)
                self.assertFalse(heap.exists())
                self.assertTrue(private.exists())
                sidecar.unlink()

    def test_guest_first_publication(self):
        evidence = NATIVE / "evidence"
        control, candidate = (json.loads((evidence / f"publication-{name}.json").read_text())
                              for name in ("wal", "rollback"))
        for key in ("machine", "stack", "host", "qemu", "accel"):
            self.assertEqual(control[key], candidate[key])
        pins = control["sha256"]
        self.assertEqual(pins.keys(), candidate["sha256"].keys())
        self.assertEqual({k for k in pins if pins[k] != candidate["sha256"][k]}, {"system", "worker"})
        self.assertNotEqual(control["observations"][0]["before"]["identity"]["bootId"],
                            candidate["observations"][0]["before"]["identity"]["bootId"])
        for report in (control, candidate):
            self.assertEqual(report["suite"], "service-files")
            self.assertEqual(report["boots"], [{"action": "service-files", "termination": "unmounted"}])
            observations, files = report["observations"], report["files"]
            checked = measure_files(observations, files)
            service = checked["service"]
            self.assertEqual([w["activity"] for w in service["windows"]],
                             ["quiet", "quiet", "sleep-snapshot", "quiet"])
            self.assertTrue(all(g["activity"] == "quiet" for g in service["gaps"]))
            sleep = service["windows"][2]
            self.assertEqual(sleep["attempts"], {"wake": 0, "snapshot": 5, "delivery": 0})
            for pair in files["before"]["privateHeaps"]:
                self.assertEqual((pair["main"]["bytes"], pair["wal"]["bytes"]), ("4096", "152472"))
            if report is control:
                self.assertNotIn("invalid", report)
                self.assertEqual(verify_files(observations, files), report["checks"])
            else:
                # This experiment can have zero new writes to an original WAL.
                # The production WAL check must still reject that observation.
                self.assertEqual(report["invalid"], "missing first sleep writeback for a heap file")
                with self.assertRaisesRegex(ValueError, report["invalid"]):
                    verify_files(observations, files)
                self.assertEqual(files["pageSize"], 4096)
                for row in checked["databases"]:
                    self.assertLessEqual(row["walPages"], (152472 + 4095) // 4096)
            self.assertTrue(all(row["mainPages"] > 0 for row in checked["databases"]))
            self.assertEqual(int(sleep["volume"]["writtenBytes"]),
                             137_183_232 if report is control else 70_983_680)

    def test_publication_fault_report(self):
        report = json.loads((NATIVE / "evidence/publication-recovery.json").read_text())
        self.assertEqual(report["host"], HOST_CASES)
        self.assertEqual(report["worker"], WORKER_CASES)
        self.assertEqual(len(set(report["host"] + report["worker"])), 20)
        self.assertEqual(set(report["worker_sha256"]), {"candidate", "control", "faults"})
        self.assertEqual(len(set(report["worker_sha256"].values())), 3)
        for path in ("first-publication.patch", "publication-token.patch",
                     "publication-cuts.patch", "publication-fault.c"):
            self.assertEqual(report["fixture_sha256"][path],
                             sha256((NATIVE / "experiments" / path).read_bytes()).hexdigest())

    def test_publication_rename_survivors(self):
        evidence = NATIVE / "evidence"
        immediate, delayed, service = [
            json.loads((evidence / f"publication-{name}.json").read_text())
            for name in ("ordinary", "writeback", "rollback")
        ]
        self.assertEqual(immediate["suite"], "ordinary")
        self.assertEqual(delayed["suite"], "writeback")
        self.assertEqual(delayed["checks"], verify_writeback(delayed["observations"]))
        self.assertEqual(immediate["sha256"].keys(), delayed["sha256"].keys())
        for key, digest in immediate["sha256"].items():
            if key != "system":
                self.assertEqual(digest, delayed["sha256"][key], key)
        for key in ("worker", "kernel", "boot", "peer"):
            self.assertEqual(immediate["sha256"][key], service["sha256"][key], key)
        for report, survived in ((immediate, False), (delayed, True)):
            self.assertNotIn("invalid", report)
            self.assertEqual(report["boots"][:4], [
                {"action": action, "termination": "SIGKILL" if action == "first-rename" else "unmounted"}
                for action in ("first-seed", "first-rename", "read", "read")
            ])
            first = report["checks"]["first-rename"]
            # This pair witnessed both outcomes. The immediate suite itself
            # accepts either result when a new guest is interrupted.
            self.assertIs(first["orphan_survived"], survived)
            self.assertNotEqual(first["checkpoint"]["ref"], first["orphan_ref"])
            self.assertEqual(first["replayed_inputs"], [6, 0])
            self.assertEqual(first["recovered_counts"], [1, 1])

    def test_journal_transition_interruptions(self):
        data = json.loads((NATIVE / "evidence/virtual-power-publication.json").read_text())
        self.assertEqual(data["suite"], "publication")
        self.assertNotIn("invalid", data)
        self.assertIn("guest flushes enabled", data["machine"])
        self.assertIn("/dev/vda /state ext4 rw", data["stack"])
        self.assertTrue(data["stack"].endswith("data=ordered 0 0 write back"))
        self.assertEqual(data["boots"], [
            {"action": "first-seed", "termination": "unmounted"},
            *[{"action": action, "termination": "unmounted" if action == "read" else "SIGKILL"}
              for phase in PUBLICATION_CUTS for action in (phase, "read", "read")],
        ])
        for pin, file in (("probe", "publication-power.c"), ("candidate", "first-publication.patch"),
                          ("stages", "publication-cuts.patch")):
            self.assertEqual(data["sha256"][pin],
                             sha256((NATIVE / "experiments" / file).read_bytes()).hexdigest())
        checks = verify_publication_power(data["observations"])
        self.assertEqual(checks, data["checks"])
        self.assertEqual(len({row["unpruned_journal_sha256"] for row in checks.values()}), 1)
        self.assertEqual(len({row["checkpoint"]["token"] for row in checks.values()}), 4)
        for row in checks.values():
            self.assertEqual(row["replayed_inputs"], [6, 0])
            self.assertEqual(row["recovered_counts"], [1, 1])
