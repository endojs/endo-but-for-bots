"""Regression controls for the native integration gate. Do not modify the checkout."""

from copy import deepcopy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import workflow as w


class ProtocolTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = w.catalog()
        cls.owners = w.load(w.HERE / "ownership.json")

    def test_working_tree_including_untracked_sources(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "new-adapter").mkdir()
            new = root / "new-adapter/whatever.rs"
            new.touch()
            with self.assertRaisesRegex(ValueError, "whatever.rs"):
                w.owners_ok(w.sources(root), {}, set(self.data["nodes"]))
            (root / "alias").symlink_to(new)
            with self.assertRaisesRegex(ValueError, "linked source"):
                w.sources(root)

    def test_graph_impact_includes_outer_code_and_test(self):
        self.assertIn("fuel-balance", w.impact(self.data, "TRACE-1")["applies"])
        gc = w.impact(self.data, "CLEANUP69-FUEL-1")
        self.assertTrue(any(s.startswith("src/store/finalization_inventory/fuel.rs:")
                            for s in gc["citations"]))
        self.assertTrue(any("/tests/successor/process.rs:" in s for s in gc["citations"]))
        cold = w.impact(self.data, "WAKE-HIT-1")
        self.assertEqual(cold["configuration"]["profile"], 47)
        self.assertIn("src/sqlite.rs", cold["mapping"]["implementation"])
        self.assertIn("vat_wake::cold_bound_object_map_profile47_at_two_scales",
                      cold["mapping"]["witnesses"])

    def test_preserving_union_does_not_allow_swapped_edges(self):
        for field, replacement in [
            ("witnesses", []),
            ("witnesses", ["sqlite::rollback_one_delivery_then_reopen_with_ordered_outputs"]),
            ("implementation", ["src/sqlite.rs"]),
            ("scope", "entire release"),
        ]:
            recipe = deepcopy(self.data["recipe"])
            recipe["requirements"]["WAKE-HIT-1"][field] = replacement
            with self.subTest(field=field), self.assertRaises(ValueError):
                w.validate_slice(recipe, self.data["baseline"], self.owners, self.data["requirements"])

    def test_features_and_debt(self):
        recipe = deepcopy(self.data["recipe"])
        recipe["features"] = ["browser-cli"]
        with self.assertRaises(ValueError):
            w.validate_slice(recipe, self.data["baseline"], self.owners, self.data["requirements"])
        status = {"nodes": list(self.data["nodes"].values()), "units": []}
        with self.assertRaisesRegex(ValueError, "debt"):
            w.check_baseline(status, {"new-untested"}, self.data["baseline"])
        status = deepcopy(status)
        for node in status["nodes"]:
            if node["id"] == "fuel-balance":
                node["status"] = "drift"
        with self.assertRaisesRegex(ValueError, "fuel-balance"):
            w.check_baseline(status, set(), self.data["baseline"])

    def test_empty_build_and_fake_pass(self):
        with self.assertRaises(ValueError):
            list(w.commands(self.data, ""))
        name = "vat_wake::cold_bound_object_map_profile47_at_two_scales"
        test = name.split("::")[1]
        summary = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out;\n"
        def result(output):
            return f"test {test} ... ok\n\nsuccesses:\n{output}\nsuccesses:\n    {test}\n\n{summary}"
        with self.assertRaisesRegex(ValueError, "two-scale"):
            w.check_output(name, 0, result(""))
        counts = "reads=134 bytes=7143 fuel=68 sqlite_records=117 sqlite_bytes=7371"
        rows = "".join(f"\nrunning 1 test\nbound object wake {counts}\ntest cold_guest_child ... ok\n"
                       f"{summary}profile 47 bound Map.get at {size}: {counts}; checkpoint\n"
                       for size in [1024, 1000000])
        w.check_output(name, 0, result(rows))
        for case in (rows.replace("134", "135"), rows.replace("1000000", "1024"),
                     rows.replace("68", "69"), rows.replace("7371", "7372"),
                     rows.replace("child ... ok", "child ... ignored")):
            with self.assertRaises(ValueError):
                w.check_output(name, 0, result(case))
        with self.assertRaises(ValueError):
            w.check_output(name, 101, result(rows))

    def test_changed_input_invalidates_observed_state(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            w.save(root / "observation.json", {"inputs": "old"})
            with patch.object(w, "fingerprint", return_value="new"):
                with self.assertRaisesRegex(ValueError, "stale"):
                    w.verify(self.data, root)

    def test_changes_to_different_inputs_invalidate_evidence(self):
        original = w.inputs()
        with patch.object(w, "inputs", return_value=original):
            baseline = w.fingerprint()
            for suffix in ("src/sqlite.rs", "Cargo.lock", "spec/nodes/vat-wake.md",
                           "tests/vat_wake.rs", "targets/native/cold-map.json"):
                files = next(group["files"] for group in original.values()
                             if any(p.endswith(suffix) for p in group["files"]))
                name = next(p for p in files if p.endswith(suffix))
                with self.subTest(name=name), patch.dict(files, {name: "changed"}):
                    self.assertNotEqual(w.fingerprint(), baseline)

    def test_provisional_run_cannot_promote(self):
        data = {**self.data, "blockers": ["historical witness"]}
        with patch.object(w, "verify", return_value={"outcome": "observed"}):
            with self.assertRaisesRegex(ValueError, "promotion blocked"):
                w.accept(data, Path("."))

    def test_contract_copies_are_identical_and_separate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            w.packets(root)
            for role in ("implementer", "checks"):
                files = {p.relative_to(root / role) for p in (root / role).rglob("*") if p.is_file()}
                self.assertTrue(files)
                self.assertTrue(all(p.parts[0] == "spec" and p.suffix in (".md", ".json") for p in files))
                for rel in files:
                    self.assertEqual((root / role / rel).read_bytes(), w.packet_files()[str(rel)])
                    self.assertNotIn("## Decisions", (root / role / rel).read_text())
                    self.assertNotIn("## Implementation evidence", (root / role / rel).read_text())
            contract = Path("spec/nodes/vat-wake.md")
            (root / "checks" / contract).write_text("changed")
            self.assertNotEqual((root / "implementer" / contract).read_text(), "changed")

    def test_duplicate_keys_are_invalid(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "r.json"
            file.write_text('{"x":1,"x":2}')
            with self.assertRaises(ValueError):
                w.load(file)


if __name__ == "__main__":
    unittest.main()
