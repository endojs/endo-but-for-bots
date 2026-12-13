"""Exercise the external controller without requiring QEMU in normal CI."""

from argparse import Namespace
from pathlib import Path
import signal
import unittest
from unittest.mock import patch

from virtual_power import boot


STACK = "IH-STACK linux node /dev/vda /state ext4 rw,relatime,data=ordered 0 0 write back"
BEFORE = 'IH-POWER {"event":"before"}'
WAL = 'IH-POWER {"event":"cut","phase":"wal-after-sync"}'


class ControllerTest(unittest.TestCase):
    def simulate(self, lines, *, exit_code=-signal.SIGKILL, previous=None):
        args = Namespace(accel="tcg", kernel="kernel", timeout=1)
        report = {"boots": []}
        if previous:
            report["stack"] = previous
        with patch("virtual_power.sys.stderr"), patch("virtual_power.subprocess.Popen") as popen, \
                patch("virtual_power.serial_lines", return_value=iter(lines)):
            guest = popen.return_value.__enter__.return_value
            guest.wait.return_value = exit_code
            guest.poll.return_value = exit_code
            boot(args, Path("system"), Path("state"), "wal-after-sync", report)
            guest.kill.assert_called_once()
        return report["boots"]

    def test_exact_guest_cut(self):
        self.assertEqual(self.simulate([STACK, BEFORE, WAL]),
                         [{"action": "wal-after-sync", "termination": "SIGKILL"}])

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
