"""Exercise the external controller without requiring QEMU in normal CI."""

from argparse import Namespace
from io import StringIO
import json
from pathlib import Path
import signal
import unittest
from unittest.mock import patch

from virtual_power import boot, main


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
