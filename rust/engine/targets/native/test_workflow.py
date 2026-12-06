"""Negative controls for the native inventory and smoke observer."""

import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import workflow


class InventoryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.inventory = workflow.read_json(workflow.NATIVE / "ownership.json")
        cls.recipe = workflow.read_json(workflow.NATIVE / "recipes/uint8array-harden.json")
        cls.current = workflow.current_sources()

    def test_unowned_source(self):
        current = self.current | {"rust/engine/ironhorse-vm/src/unowned.rs"}
        with self.assertRaisesRegex(workflow.GateError, "unowned paths"):
            workflow.audit_inventory(self.inventory, current)

    def test_missing_owned_source(self):
        owned = next(iter(self.inventory["owned_paths"]))
        with self.assertRaisesRegex(workflow.GateError, "baseline production paths missing"):
            workflow.audit_inventory(self.inventory, self.current - {owned})

    def test_narrowed_baseline(self):
        inventory = copy.deepcopy(self.inventory)
        omitted = next(iter(inventory["owned_paths"]))
        del inventory["owned_paths"][omitted]
        with self.assertRaisesRegex(workflow.GateError, "narrowed baseline"):
            workflow.audit_inventory(inventory, self.current - {omitted})

    def test_changed_inherited_file(self):
        changed = next(iter(self.inventory["inherited_unmapped"]))
        read_bytes = Path.read_bytes

        def changed_read(path):
            return b"changed" if path == workflow.ROOT / changed else read_bytes(path)

        with patch.object(Path, "read_bytes", changed_read):
            with self.assertRaisesRegex(workflow.GateError, "changed unmapped production"):
                workflow.audit_inventory(self.inventory, self.current)

    def test_zero_mapped_paths(self):
        inventory = copy.deepcopy(self.inventory)
        inventory["inherited_unmapped"].update({
            path: mapping["baseline_blob"] for path, mapping in inventory["owned_paths"].items()
        })
        inventory["owned_paths"].clear()
        with self.assertRaisesRegex(workflow.GateError, "ownership mapping disagree"):
            workflow.audit_recipe(self.recipe, inventory["owned_paths"])

    def test_empty_recipe(self):
        recipe = copy.deepcopy(self.recipe)
        recipe["smoke"].clear()
        for obligation in recipe["requirements"].values():
            obligation["smoke"].clear()
        with self.assertRaisesRegex(workflow.GateError, "required inherited smoke"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_missing_named_test(self):
        recipe = copy.deepcopy(self.recipe)
        recipe["smoke"]["native-semantics"]["case"] = "missing_test_name"
        with self.assertRaisesRegex(workflow.GateError, "named smoke test missing"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_sources_and_helpers_in_fingerprint(self):
        paths = workflow.tracked_inputs()
        self.assertTrue({witness["source"] for witness in self.recipe["smoke"].values()} <= paths)
        self.assertIn("rust/endo/ironhorse-store-sqlite/tests/common/mod.rs", paths)


class SmokeTests(unittest.TestCase):
    def setUp(self):
        self.recipe = workflow.read_json(workflow.NATIVE / "recipes/uint8array-harden.json")
        self.witness = self.recipe["smoke"]["native-semantics"]

    def test_filtered_test(self):
        output = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored;"
        with self.assertRaisesRegex(workflow.GateError, "exactly one test"):
            workflow.verdict(self.witness, output, 0)

    def test_ignored_test(self):
        output = f"running 1 test\ntest {self.witness['case']} ... ignored"
        with self.assertRaisesRegex(workflow.GateError, "passing test verdict missing"):
            workflow.verdict(self.witness, output, 0)

    def test_wrong_test(self):
        output = "running 1 test\ntest different_name ... ok"
        with self.assertRaisesRegex(workflow.GateError, "passing test verdict missing"):
            workflow.verdict(self.witness, output, 0)

    def test_changed_input_digest(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp)
            (output / "observation.json").write_text(json.dumps({"inputs": "prior"}))
            with patch.object(workflow, "fingerprint", return_value="changed"):
                with self.assertRaisesRegex(workflow.GateError, "observation inputs changed"):
                    workflow.verify(output, self.recipe)


if __name__ == "__main__":
    unittest.main()
