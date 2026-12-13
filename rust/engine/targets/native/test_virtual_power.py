"""Exercise the external controller without requiring QEMU in normal CI."""

from argparse import Namespace
from io import StringIO
import json
from pathlib import Path
import signal
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import call, patch

from virtual_power import boot, main, run


STACK = "IH-STACK linux node /dev/vda /state ext4 rw,relatime,data=ordered 0 0 write back"
BEFORE = 'IH-POWER {"event":"before"}'
WAL = 'IH-POWER {"event":"cut","phase":"wal-after-sync"}'


class ControllerTest(unittest.TestCase):
    def simulate(self, lines, *, exit_code=-signal.SIGKILL, previous=None,
                 action="wal-after-sync"):
        args = Namespace(accel="tcg", kernel="kernel", timeout=1)
        report = {"boots": []}
        if previous:
            report["stack"] = previous
        with patch("virtual_power.sys.stderr"), patch("virtual_power.subprocess.Popen") as popen, \
                patch("virtual_power.serial_lines", return_value=iter(lines)):
            guest = popen.return_value.__enter__.return_value
            guest.wait.return_value = exit_code
            guest.poll.return_value = exit_code
            boot(args, Path("system"), Path("state"), action, report)
            guest.kill.assert_called_once()
        return report["boots"]

    def test_exact_guest_cut(self):
        self.assertEqual(self.simulate([STACK, BEFORE, WAL]),
                         [{"action": "wal-after-sync", "termination": "SIGKILL"}])

    def test_published_fold_requires_its_own_cut(self):
        action = "published-fold"
        cut = WAL.replace("wal-after-sync", action)
        self.assertEqual(self.simulate([STACK, BEFORE, cut], action=action),
                         [{"action": action, "termination": "SIGKILL"}])
        for other in ("first-fold", "wal-after-sync", "snapshot"):
            with self.subTest(other=other), self.assertRaisesRegex(ValueError, "unexpected cut"):
                self.simulate([STACK, BEFORE, cut.replace(action, other)], action=action)

    def test_missing_or_unrelated_cut(self):
        for lines in (
            [STACK, BEFORE, "IH-CLOSED"],
            [STACK, BEFORE, "IH-ERROR"],
            [STACK, BEFORE, WAL.replace("after", "before")],
            [STACK, BEFORE, BEFORE, WAL],
            [STACK, WAL],
            [BEFORE, WAL],
            [STACK.replace("vda", "vdb"), BEFORE, WAL],
        ):
            with self.subTest(lines=lines), self.assertRaises((ValueError, RuntimeError)):
                self.simulate(lines)

    def test_unexpected_guest_exit(self):
        for code in (0, 1, -signal.SIGTERM):
            with self.subTest(code=code), self.assertRaisesRegex(RuntimeError, "did not die"):
                self.simulate([STACK, BEFORE, WAL], exit_code=code)

    def test_changed_guest_stack(self):
        with self.assertRaisesRegex(ValueError, "guest configuration"):
            self.simulate([STACK, BEFORE, WAL], previous="different kernel")

    def test_write_sample_requires_matching_guest_and_volume(self):
        mount = STACK.replace("relatime", "noatime")
        row = 'IH-WRITES {"mode":"legacy","payloadMiB":16,"workload":"clean"}'
        action = "writes-legacy-16"
        boots = self.simulate([mount, row, "IH-CLOSED"], action=action)
        self.assertEqual(boots, [{"action": action, "termination": "unmounted"}])
        for lines in (
            [STACK, row, "IH-CLOSED"],
            [mount, row.replace("legacy", "incremental"), "IH-CLOSED"],
            [mount, row.replace("16", "100"), "IH-CLOSED"],
            [mount, "IH-CLOSED"],
            [mount, WAL],
        ):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                self.simulate(lines, action=action)

    def test_daemon_measurement_is_one_report_on_the_quiet_volume(self):
        mount = STACK.replace("relatime", "noatime")
        observation = 'IH-DAEMON {"samples":[]}'
        action = "daemon-writes"
        self.assertEqual(self.simulate([mount, observation, "IH-CLOSED"], action=action),
                         [{"action": action, "termination": "unmounted"}])
        for lines in ([STACK, observation], [mount], [mount, observation, observation],
                      [mount, BEFORE], [mount, WAL]):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                self.simulate([*lines, "IH-CLOSED"], action=action)
        with self.assertRaisesRegex(ValueError, "unexpected daemon"):
            self.simulate([mount, observation, "IH-CLOSED"], action="writes-legacy-16")

    def test_array_measurement_requires_one_report_and_clean_unmount(self):
        mount = STACK.replace("relatime", "noatime")
        observation = 'IH-ARRAYS {"workloads":[]}'
        for action in ("arrays-baseline", "arrays-reserved"):
            with self.subTest(action=action):
                self.assertEqual(
                    self.simulate([mount, observation, "IH-CLOSED"], action=action),
                    [{"action": action, "termination": "unmounted"}],
                )
        for lines in (
            [mount],
            [mount, observation, observation],
            [mount, BEFORE, observation],
            [STACK, observation],
            [mount.replace("write back", "write through"), observation],
        ):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                self.simulate([*lines, "IH-CLOSED"], action="arrays-baseline")
        with self.assertRaisesRegex(RuntimeError, "guest error"):
            self.simulate([mount, observation, "IH-ERROR"], action="arrays-reserved")
        with self.assertRaisesRegex(RuntimeError, "missing guest boundary"):
            self.simulate([mount, observation], action="arrays-reserved")
        with self.assertRaisesRegex(ValueError, "unexpected array measurement"):
            self.simulate([mount, observation, "IH-CLOSED"], action="daemon-writes")

    def test_array_pair_keeps_failed_comparison_and_uses_fresh_volumes(self):
        with TemporaryDirectory() as directory:
            scratch = Path(directory)
            input_kernel = scratch / "input-kernel"
            input_kernel.touch()
            args = Namespace(suite="arrays", accel="tcg", kernel=input_kernel)
            system = scratch / "system.raw"
            baseline = {"workerSha256": "baseline"}
            reserved = {"workerSha256": "reserved"}
            observations = [{"observation": baseline}, {"observation": reserved}]
            with (
                patch("virtual_power.system_image", return_value=system) as stage,
                patch("virtual_power.platform.platform", return_value="host"),
                patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                patch("virtual_power.digest", side_effect=lambda path: path.name),
                patch("virtual_power.image") as format_disk,
                patch("virtual_power.boot", side_effect=observations) as boot_guest,
                patch(
                    "array_writes.verify_array_writes", side_effect=ValueError("bad comparison")
                ) as verify,
            ):
                report = run(args, scratch)
            stage.assert_called_once()
            disks = [scratch / "arrays-baseline.raw", scratch / "arrays-reserved.raw"]
            self.assertEqual(format_disk.call_args_list, [call(disk, 2048) for disk in disks])
            self.assertEqual(
                [request.args[1:4] for request in boot_guest.call_args_list],
                [(system, disk, disk.stem) for disk in disks],
            )
            self.assertEqual(report["observations"], {"baseline": baseline, "reserved": reserved})
            self.assertEqual(report["sha256"]["baseline_worker"], "baseline-worker")
            self.assertEqual(report["sha256"]["worker"], "worker")
            self.assertEqual(report["invalid"], "bad comparison")
            verify.assert_called_once_with(report["observations"], report["sha256"])

    def test_baseline_worker_is_an_arrays_only_argument(self):
        argv = ["virtual_power.py", "--kernel", "unused", "--rootfs", "unused",
                "--worker", "unused", "--accel", "tcg"]
        for arguments, diagnostic in (
            (["--suite", "arrays"], "--suite arrays requires --baseline-worker"),
            (["--baseline-worker", "unused"], "--baseline-worker requires --suite arrays"),
        ):
            with self.subTest(arguments=arguments), patch("sys.argv", argv + arguments), \
                    patch("sys.stderr", new_callable=StringIO) as output:
                with self.assertRaises(SystemExit) as error:
                    main()
                self.assertEqual(error.exception.code, 2)
                self.assertIn(diagnostic, output.getvalue())

    def test_failed_write_comparison_preserves_observations(self):
        argv = ["virtual_power.py", "--kernel", "unused", "--rootfs", "unused",
                "--worker", "unused", "--accel", "tcg", "--suite", "writes"]
        for failure in ({"invalid": "bad sample"}, {"regressions": ["more writes"]}):
            report = {"samples": [{"payloadMiB": 16}], **failure}
            with self.subTest(failure=failure), patch("sys.argv", argv), \
                    patch("virtual_power.run", return_value=report), \
                    patch("sys.stdout", new_callable=StringIO) as output:
                with self.assertRaises(SystemExit) as error:
                    main()
                self.assertTrue(error.exception.code)
                self.assertEqual(json.loads(output.getvalue()), report)
