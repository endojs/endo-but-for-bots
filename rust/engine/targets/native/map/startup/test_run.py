"""Synthetic controls for the paired startup probe verifier."""

from copy import deepcopy
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import run
from check import renumber, synthetic


def artifact_records(source, executable):
    specs = (
        ("ironhorse_vm", "rust/engine/ironhorse-vm", "0.0.2",
         ["native-view-harden", "consensus"]),
        ("ironhorse_snapshot", "rust/engine/ironhorse-snapshot", "0.0.2", []),
        ("ironhorse_store_sqlite", "rust/endo/ironhorse-store-sqlite", "0.1.0", []),
        ("endo", "rust/endo", "0.1.0", ["native-delivery"]),
        (run.TARGET, "rust/endo", "0.1.0", ["native-delivery"]),
    )
    for name, crate, version, features in specs:
        test = name == run.TARGET
        yield {
            "reason": "compiler-artifact",
            "target": {
                "name": name,
                "kind": ["test" if test else "lib"],
                "src_path": str(source / crate / (f"tests/{name}.rs" if test else "src/lib.rs")),
            },
            "package_id": f"path+{(source / crate).as_uri()}#{version}",
            "profile": {
                "opt_level": "3",
                "debug_assertions": False,
                "overflow_checks": True,
                "test": test,
            },
            "features": features,
            "executable": str(executable) if test else None,
        }
    yield {"reason": "build-finished", "success": True}


def release_rows():
    original, observed, traces = synthetic()
    lineage = []
    for control, row, trace in zip(original, observed, traces):
        size, case = row["size"], row["case"]
        index = {"first": 0, "middle": size // 2, "last": size - 1}.get(case, 0x57461 % size)
        value = case not in ("miss", "plain")
        hit = value and case != "alias"
        marker = [0] if case == "miss" else []
        if value:
            number = run.workflow.reference_marker(index) + int(case in ("edit", "alias"))
            marker = list((number & 0xffffffff).to_bytes(4, "little"))
        fields = dict(
            keys=int(case not in ("plain", "alias")), rows=int(hit), kindReads=2 * int(hit),
            kindRows=2 * int(hit), order=0, scans=0, headerWrites=0, entryWrites=0,
            retire=0, trace=0, puts=0, deletes=0, mapBytes=0, controlWrites=0, raw=1, steps=1,
            marker=marker, selected=[index] if hit else [],
            referenceKinds=[4 * index, 4 * index + 2] if hit else [],
            bodies=[4 * index + 2, 4 * index + 3] if value else [],
        )
        if hit:
            for event in trace["events"]:
                if event[2] == "sql.row":
                    event[3] = index
        else:
            trace["events"] = [event for event in trace["events"] if event[2] != "sql.row"]
            renumber(trace)
            fields["logicalBytes"] = 50
        control.update(fields)
        row.update(fields)
        before = int(case == "alias")
        trace.update(before=before, after=before + 1, profile=[1] * 32,
                     recorderBytes=2048, sqlite="3.49.1")
        seed = f"{size}:{'alias' if case == 'alias' else 'baseline'}"
        lineage.append(dict(size=size, case=case, sha256=hashlib.sha256(seed.encode()).hexdigest()))
    return original, observed, traces, lineage


def release_log(rows, traces=(), lineage=()):
    lines = ["running 1 test"]
    for prefix, records in (("M4R1", rows), ("START1", traces), ("LINEAGE1", lineage)):
        lines.extend(f"{prefix} {json.dumps(record)}" for record in records)
    lines.extend(["test reference_wake_matrix ... ok",
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"])
    return "\n".join(lines) + "\n"


class PairedProbeTests(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name).resolve()
        self.source = self.folder / "release source"
        self.executable = self.folder / "target/release/deps" / run.TARGET

    def write_build(self, folder, records):
        (folder / "build.jsonl").write_text("".join(json.dumps(row) + "\n" for row in records))

    def write_pair(self, original, observed, traces, lineage, *, control_traces=()):
        manifest = {}
        for mode, log in (
            ("normal", release_log(original, control_traces)),
            ("observer", release_log(observed, traces, lineage)),
        ):
            arm = self.folder / mode
            arm.mkdir(exist_ok=True)
            self.write_build(arm, artifact_records(self.source, self.executable))
            (arm / "build.log").write_text(f"Cargo diagnostics for {mode}\n")
            (arm / run.TARGET).write_bytes(mode.encode())
            (arm / "raw.log").write_text(log)
            _, features = run.artifacts(arm, str(self.source))
            manifest[mode] = dict(
                source=str(self.source), features=features, binary=run.digest(arm / run.TARGET),
                raw=run.digest(arm / "raw.log"), cargo=run.digest(arm / "build.jsonl"),
                diagnostics=run.digest(arm / "build.log"),
            )
        return manifest

    def test_extracts_release_executable_and_sorted_features(self):
        self.write_build(self.folder, artifact_records(self.source, self.executable))
        executable, features = run.artifacts(self.folder, str(self.source))
        self.assertEqual(executable, self.executable)
        self.assertEqual(features["ironhorse_vm"], ["consensus", "native-view-harden"])
        self.assertEqual(features["endo"], features[run.TARGET])

    def test_rejects_incorrect_release_artifacts(self):
        good = list(artifact_records(self.source, self.executable))
        mutations = (
            ("wrong source", lambda records: records[0]["target"].update(src_path="/wrong/src/lib.rs"),
             "incorrect release artifact for ironhorse_vm"),
            ("wrong package", lambda records: records[4].update(package_id=records[0]["package_id"]),
             f"incorrect release artifact for {run.TARGET}"),
            ("wrong profile", lambda records: records[0]["profile"].update(debug_assertions=True),
             "incorrect release artifact for ironhorse_vm"),
            ("missing artifact", lambda records: records.pop(1), "unexpected release features"),
            ("missing feature", lambda records: records[0]["features"].remove("consensus"),
             "unexpected release features"),
            ("test hooks", lambda records: records[2]["features"].append("publication-test-hooks"),
             "unexpected release features"),
            ("test features differ", lambda records: records[4]["features"].append("test-extra"),
             "unexpected release features"),
            ("unfinished build", lambda records: records.pop(), "build did not succeed"),
        )
        for name, mutate, error in mutations:
            with self.subTest(name=name):
                records = deepcopy(good)
                mutate(records)
                self.write_build(self.folder, records)
                with self.assertRaisesRegex(ValueError, error):
                    run.artifacts(self.folder, str(self.source))

    def test_requires_exactly_one_passing_release_matrix(self):
        original, _, _, _ = release_rows()
        log = release_log(original)
        self.assertEqual(run.decode(log), original)
        for old, new in (
            ("running 1 test", "running 2 tests"),
            ("reference_wake_matrix ... ok", "other_test ... ok"),
            ("reference_wake_matrix ... ok", "reference_wake_matrix ... FAILED"),
            ("test result: ok.", "test result: FAILED."),
            ("1 passed; 0 failed", "2 passed; 0 failed"),
        ):
            with self.subTest(new=new), self.assertRaisesRegex(ValueError, "one passing release matrix"):
                run.decode(log.replace(old, new))
        with self.assertRaisesRegex(run.workflow.GateError, "sixteen distinct child cases"):
            run.decode(release_log(original[:-1]))

    def test_verifies_pair_and_archive(self):
        manifest = self.write_pair(*release_rows())
        summary = run.verify_logs(self.folder, manifest)
        self.assertEqual(len(summary["probes"]), 16)
        for mode in ("normal", "observer"):
            (self.folder / mode / run.TARGET).unlink()
        self.assertEqual(run.verify_logs(self.folder, manifest, archived=True), summary)

    def test_rejects_observer_trace_in_control(self):
        original, observed, traces, lineage = release_rows()
        manifest = self.write_pair(original, observed, traces, lineage, control_traces=traces[:1])
        with self.assertRaisesRegex(ValueError, "trace in control build"):
            run.verify_logs(self.folder, manifest)

    def test_rejects_missing_observer_source(self):
        original, observed, traces, lineage = release_rows()
        del traces[0]["source"]
        manifest = self.write_pair(original, observed, traces, lineage)
        with self.assertRaisesRegex(ValueError, "invalid or duplicate source"):
            run.verify_logs(self.folder, manifest)

    def test_rejects_bad_seed_lineage(self):
        original, observed, traces, lineage = release_rows()
        mutations = (
            ("missing case", lambda rows: rows.pop(), "incomplete seed lineage"),
            ("duplicate case", lambda rows: rows.__setitem__(0, rows[1]), "incomplete seed lineage"),
            ("alias reuses seed", lambda rows: rows[0].update(sha256=rows[1]["sha256"]),
             "wrong seed lineage"),
            ("non-alias seed drift", lambda rows: rows[1].update(sha256="0" * 64),
             "wrong seed lineage"),
            ("uppercase digest", lambda rows: rows[0].update(sha256="A" * 64),
             "wrong seed lineage"),
        )
        for name, mutate, error in mutations:
            with self.subTest(name=name):
                rows = deepcopy(lineage)
                mutate(rows)
                manifest = self.write_pair(original, observed, traces, rows)
                with self.assertRaisesRegex(ValueError, error):
                    run.verify_logs(self.folder, manifest)

    def test_rejects_bad_observer_context(self):
        original, observed, traces, lineage = release_rows()
        for field, invalid in (
            ("before", True),
            ("after", 2.0),
            ("profile", 32),
            ("profile", None),
            ("profile", [-1] + [1] * 31),
            ("profile", [256] + [1] * 31),
            ("profile", [True] + [1] * 31),
            ("recorderBytes", True),
            ("recorderBytes", 0),
            ("sqlite", "invalid version"),
            ("sqlite", None),
        ):
            with self.subTest(field=field, invalid=invalid):
                rows = deepcopy(traces)
                rows[0][field] = invalid
                manifest = self.write_pair(original, observed, rows, lineage)
                with self.assertRaisesRegex(ValueError, "missing observer context"):
                    run.verify_logs(self.folder, manifest)

    def test_rejects_profile_drift(self):
        original, observed, traces, lineage = release_rows()
        traces[0]["profile"] = [2] * 32
        manifest = self.write_pair(original, observed, traces, lineage)
        with self.assertRaisesRegex(ValueError, "profile changed across probes"):
            run.verify_logs(self.folder, manifest)


if __name__ == "__main__":
    unittest.main()
