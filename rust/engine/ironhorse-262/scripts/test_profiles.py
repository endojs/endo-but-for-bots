"""Tests for profiles.py: the tables, the expectation extractors, the grade
parser and the fetch's digest check. Run with
python3 -m unittest discover -s rust/engine/ironhorse-262/scripts -p 'test_*.py'.
"""

import hashlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import profiles  # noqa: E402


class Tables(unittest.TestCase):
    def test_every_profile_is_pinned(self):
        pins = profiles.manifest()
        table = profiles.profiles()
        self.assertEqual(sorted(pins), sorted(table))
        for name, profile in table.items():
            paths = {pin["path"] for pin in pins[name]}
            for helper in profile["helpers"]:
                self.assertIn(helper, paths, name)
            if profile["adapter"] in ("script", "output"):
                self.assertTrue(any(profile["cases"].search(path) for path in paths), name)
                known = profiles.PROFILES / name / "known-failures.txt"
                self.assertTrue(known.is_file(), name)

    def test_adapters_are_known(self):
        for name, profile in profiles.profiles().items():
            self.assertIn(profile["adapter"], ("script", "output", "pending"), name)
            if profile["adapter"] == "output":
                self.assertIn(name, profiles.EXPECTED)


class Extractors(unittest.TestCase):
    def test_strict_directive(self):
        self.assertTrue(profiles.STRICT.match('// c\n/* d */\n"use strict";\nx'))
        self.assertTrue(profiles.STRICT.match("'use strict'"))
        self.assertFalse(profiles.STRICT.match('x;\n"use strict";'))
        self.assertFalse(profiles.STRICT.match('function f() { "use strict"; }'))

    def test_duktape_blocks(self):
        text = "/*===\na\nb\n===*/\nprint('a');\n/* not a block */\n/*===\nc\n===*/\n"
        self.assertEqual(profiles.duktape_expected(None, "t.js", text, {}), {"exact": "a\nb\nc\n"})

    def test_hermes_checks(self):
        text = (
            "// RUN: %hermes %s | %FileCheck --match-full-lines %s\n"
            "// CHECK-LABEL: one\n//CHECK-NEXT: two\n// CHECK: three\n"
        )
        self.assertEqual(
            profiles.hermes_expected(None, "t.js", text, {}),
            {
                "checks": [["CHECK-LABEL", "one"], ["CHECK-NEXT", "two"], ["CHECK", "three"]],
                "fullLines": True,
            },
        )
        partial = text + "// RUN: %hermes -O %s | %FileCheck %s\n"
        self.assertFalse(profiles.hermes_expected(None, "t.js", partial, {})["fullLines"])
        self.assertIsNone(profiles.hermes_expected(None, "t.js", "print(1)", {}))

    def test_chakra_baseline(self):
        with tempfile.TemporaryDirectory() as cache:
            Path(cache, "a.baseline").write_text("x\r\ny\r\n")
            pins = {"a.js": {}, "a.baseline": {}}
            self.assertEqual(
                profiles.chakra_expected(Path(cache), "a.js", "", pins), {"exact": "x\ny\n"}
            )
            self.assertIsNone(profiles.chakra_expected(Path(cache), "b.js", "", pins))


class Grade(unittest.TestCase):
    def test_total_line(self):
        with tempfile.TemporaryDirectory() as directory:
            yaml = Path(directory, "r.yaml")
            yaml.write_text(
                "skip:\n  total: {PASS: 9}\ngrade:\n  gate: normal\n"
                "  total: {PASS: 13, FAIL: 7, XFAIL: 2, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
            )
            counts = profiles.grade_counts(yaml)
            self.assertEqual(counts["pass"], 13)
            self.assertEqual(counts["fail"], 7)
            self.assertEqual(counts["xfail"], 2)
            self.assertEqual(profiles.grade_counts(Path(directory, "missing.yaml")), {})


class Fetch(unittest.TestCase):
    def fetch(self, body, digest):
        pin = {"project": "o/r", "revision": "0" * 40, "path": "t/a.js", "sha256": digest}
        response = mock.MagicMock()
        response.__enter__.return_value = io.BytesIO(body)
        with tempfile.TemporaryDirectory() as cache, mock.patch.object(
            profiles, "manifest", return_value={"p": [pin]}
        ), mock.patch.object(profiles.urllib.request, "urlopen", return_value=response):
            status = profiles.fetch(SimpleNamespace(cache=cache, offline=False, profiles=[]))
            return status, Path(cache, "p", "t", "a.js").is_file()

    def test_pinned_digest_is_kept(self):
        body = b"assert(true);\n"
        self.assertEqual(self.fetch(body, hashlib.sha256(body).hexdigest()), (0, True))

    def test_other_digest_is_refused(self):
        self.assertEqual(self.fetch(b"changed\n", "0" * 64), (1, False))


if __name__ == "__main__":
    unittest.main()
