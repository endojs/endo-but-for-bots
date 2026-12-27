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
import generated  # noqa: E402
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
            if profile["adapter"] in ("script", "output", "generated"):
                self.assertTrue(any(profile["cases"].search(path) for path in paths), name)
                known = profiles.PROFILES / name / "known-failures.txt"
                self.assertTrue(known.is_file(), name)

    def test_adapters_are_known(self):
        for name, profile in profiles.profiles().items():
            self.assertIn(profile["adapter"], ("script", "output", "generated", "pending"), name)
            if profile["adapter"] == "output":
                self.assertIn(name, profiles.EXPECTED)
            if profile["adapter"] == "generated":
                self.assertIn(name, generated.GENERATORS)


class Generators(unittest.TestCase):
    def test_shortest_spelling_follows_number_to_string(self):
        spell = generated.shortest_spelling
        self.assertEqual(spell(False, "0", 1), "0")
        self.assertEqual(spell(True, "0", 1), "0")
        self.assertEqual(spell(False, "123", 2), "12.3")
        self.assertEqual(spell(False, "1", 22), "1e+21")
        self.assertEqual(spell(False, "1", 21), "100000000000000000000")
        self.assertEqual(spell(False, "5", -6), "5e-7")
        self.assertEqual(spell(False, "5", -5), "0.000005")
        self.assertEqual(spell(True, "17976931348623157", 309), "-1.7976931348623157e+308")

    def test_ryu_operands_keep_the_overlapping_exponent_bit(self):
        self.assertEqual(generated.ryu_operand("ieeeParts2Double(false, 6, maxMantissa)"), 0x007FFFFFFFFFFFFF)
        self.assertEqual(generated.ryu_operand("int64Bits2Double(1)"), 1)
        self.assertEqual(generated.ryu_operand("-0.0"), 1 << 63)
        self.assertEqual(generated.ryu_operand("1.0e+15 + 1.0e+0"), generated.ryu_operand("1000000000000001"))
        self.assertEqual(generated.ryu_spelling("2.9802322387695312E-8"), "2.9802322387695312e-8")
        self.assertEqual(generated.ryu_spelling("-0E0"), "0")

    def test_double_operands_are_built_from_bits(self):
        self.assertEqual(generated.double(1.0), "__double__(0x3ff00000, 0x00000000)")
        self.assertEqual(generated.double(-0.0), "__double__(0x80000000, 0x00000000)")

    def test_to_fixed_and_to_precision_tie_conflicts_are_found(self):
        # 0.5.toFixed(0) is "1" by the spec (ties up); dtoa's ties-to-even "0" conflicts.
        self.assertEqual(generated.dc_fixed_expected(0.5, 0, "", 1), ("0", "1"))
        self.assertEqual(generated.dc_fixed_expected(1.25, 1, "13", 1), ("1.3", "1.3"))
        self.assertEqual(generated.dc_fixed_expected(1e21, 2, "1", 22), (None, None))
        self.assertEqual(generated.dc_precision_expected(123.456, 4, "1235", 3), ("123.5", "123.5"))
        self.assertEqual(generated.dc_precision_expected(0.000001234, 2, "12", -5), ("0.0000012", "0.0000012"))
        self.assertEqual(generated.dc_precision_expected(1e21, 3, "1", 22), ("1.00e+21", "1.00e+21"))

    def test_go_rows_read_multiline_and_hex_fields(self):
        source = '''var quoTests = []struct {
	x, y string
}{
	{
		"7", // seven
		"-0x02",
	},
	{"-0", "1"},
}
'''
        rows = generated.go_rows(source, "quoTests")
        self.assertEqual(rows, [['"7"', '"-0x02"'], ['"-0"', '"1"']])
        self.assertEqual([generated.go_int(f) for f in rows[0]], [7, -2])
        self.assertEqual(generated.bigint(-2), "(-2n)")

    def test_regexpp_constructor_checks_skip_literal_level_errors(self):
        level = generated.regexpp_pattern_level
        self.assertTrue(level("("))
        self.assertTrue(level("a\\\\"))
        self.assertFalse(level(""))
        self.assertFalse(level("\n"))
        self.assertFalse(level("\\"))
        self.assertFalse(level("/"))

    def test_rust_strings_and_values(self):
        self.assertEqual(generated.rust_string('r#"a"b"#'), 'a"b')
        self.assertEqual(generated.rust_string('"a\\n\\u{41}\\\\"'), "a\nA\\")
        self.assertEqual(generated.rust_value("JsValue::undefined()"), "undefined")
        self.assertEqual(generated.rust_value('js_str!("x")'), '"x"')
        self.assertIsNone(generated.rust_value("JsValue::from(1)"))
        source = 'TestAction::assert_eq("f(1, 2)", js_str!("a,b"))'
        args, _ = generated.rust_args(source, source.index("("))
        self.assertEqual(args, ['"f(1, 2)"', 'js_str!("a,b")'])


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

    def test_libjs_callbacks(self):
        text = 'describe("d", () => {\n    test("a \\"b\\"", () => {});\n});\ntest("c", () => { test("x") });\n'
        self.assertEqual(profiles.libjs_callbacks(text), ['a "b"', "c"])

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
