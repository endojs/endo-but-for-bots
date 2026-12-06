"""Negative controls for literal pilot evidence validation."""

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from aot import LOADER, build_closure, corpus, independent_results
from workflow import GateError


class LiteralGateTests(unittest.TestCase):
    def test_requires_frozen_vector_ids_in_order_and_successful_process(self):
        with TemporaryDirectory() as directory:
            _, _, cases, runner = corpus(Path(directory))
            lines = [
                f"PASS {case['id']} {json.dumps(runner.expected_result(case))}"
                for case in cases
            ] + ["81/81 passed"]
            stdout = "\n".join(lines).encode()
            self.assertEqual(independent_results(stdout, 0, cases, runner),
                             [case["id"] for case in cases])
            with self.assertRaisesRegex(GateError, "exited 1"):
                independent_results(stdout, 1, cases, runner)
            with self.assertRaisesRegex(GateError, "missing expected independent verdict"):
                independent_results("\n".join([lines[1], *lines[1:]]).encode(), 0, cases, runner)

            refused = next(index for index, case in enumerate(cases) if not case["executed"])
            lines[refused] = lines[refused].replace("false", "true")
            with self.assertRaisesRegex(GateError, "expected executed=False"):
                independent_results("\n".join(lines).encode(), 0, cases, runner)

    def test_requires_compiler_free_consensus_build(self):
        def artifact(name, target, kind, features, executable=None):
            return {
                "reason": "compiler-artifact", "package_id": f"path+file:///{name}#0.0.2",
                "manifest_path": f"/{name}/Cargo.toml",
                "target": {"name": target, "kind": [kind]},
                "features": features, "executable": executable,
            }

        def report(*artifacts):
            return "\n".join(map(json.dumps, [
                *artifacts, {"reason": "build-finished", "success": True},
            ]))

        features = ["consensus", "deterministic-math"]
        provider = artifact("libm", "libm", "lib", ["force-soft-floats"])
        library = artifact("ironhorse-vm", "ironhorse_vm", "lib", features)
        binary = artifact("ironhorse-vm", LOADER, "bin", features, "/tmp/loader")
        closure, executable = build_closure(report(provider, library, binary), LOADER)
        self.assertEqual(len(closure), 3)
        self.assertEqual(executable, Path("/tmp/loader"))

        compiler = artifact("ironhorse-compile", "ironhorse_compile", "lib", [])
        with self.assertRaisesRegex(GateError, "compiler or oracle"):
            build_closure(report(provider, library, binary, compiler), LOADER)
        with self.assertRaisesRegex(GateError, "missing software math provider"):
            build_closure(report(library, binary), LOADER)
        with self.assertRaisesRegex(GateError, "unexpected effective features"):
            build_closure(report(provider, library, {**binary, "features": []}), LOADER)


if __name__ == "__main__":
    unittest.main()
