"""Run each public delivery stage in a fresh native worker."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
for name in ("historical", "provisional", "out"):
    parser.add_argument(name, type=Path)
parser.add_argument("--expected", type=Path)
args = parser.parse_args()
args.out.mkdir()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def database_files(db):
    return {suffix: digest(path) for suffix in ("", "-shm", "-wal", "-journal")
            if (path := Path(f"{db}{suffix}")).exists()}


def run(binary, profile, packet, stage, label, db=None, **values):
    env = dict(os.environ, RUST_MIN_STACK="33554432")
    env.update(IH_BOOLEAN_DURABLE_STAGE=stage, IH_BOOLEAN_DURABLE_PROFILE=profile,
               IH_BOOLEAN_DURABLE_PACKET=str(packet))
    if db is not None:
        env["IH_BOOLEAN_DURABLE_DB"] = str(db)
    env.update({f"IH_BOOLEAN_DURABLE_{key.upper()}": str(value) for key, value in values.items()})
    result = subprocess.run(
        [binary, "--exact", "boolean_type_durable_worker", "--nocapture"], timeout=30,
        cwd=args.out, env=env, text=True, capture_output=True,
    )
    (args.out / f"{label}.log").write_text(result.stdout + result.stderr)
    result.check_returncode()
    records = [json.loads(line.removeprefix("DURABLE ")) for line in result.stdout.splitlines()
               if line.startswith("DURABLE ")]
    assert len(records) == 1, (label, result.stdout)
    return records[0]


def history(binary, grammar, packet, label):
    seed = args.out / f"{label}.sqlite"
    install = run(binary, grammar, packet, "install", f"{label}-install", seed)
    assert set(database_files(seed)) == {""}
    funded = args.out / f"{label}-funded.sqlite"
    shutil.copyfile(seed, funded)
    reference = run(binary, grammar, packet, "funded", f"{label}-funded", funded)
    raw, whole = reference["result"]["b"]
    exact = args.out / f"{label}-exact.sqlite"
    shutil.copyfile(seed, exact)
    control = run(binary, grammar, packet, "exact-control", f"{label}-exact-control", exact, whole=whole)
    assert control["result"] == reference["result"]
    retry = run(binary, grammar, packet, "retry", f"{label}-retry", seed, raw=raw, whole=whole)
    for field in ("profile", "frontier", "effects", "occurrences"):
        assert retry[field] == reference[field], field
    assert retry["result"]["a"] == reference["result"]["a"]
    assert retry["result"]["b"] == reference["result"]["b"]
    assert retry["proof"]["expected"] == reference["proof"]["expected"] == install["head"]
    assert retry["proof"]["id"] == reference["proof"]["id"]
    assert retry["proof"]["transition"] == control["proof"]["transition"]
    cold = run(binary, grammar, packet, "cold", f"{label}-cold", seed)
    assert cold["proof"]["expected"] == cold["result"]["before"] == retry["head"]
    return seed, {"install": install, "funded": reference, "exactControl": control, "retry": retry, "cold": cold}


legacy_packet = args.out / "legacy-atoms"
trial_packet = args.out / "trial-atoms"
legacy_packet.mkdir()
trial_packet.mkdir()
legacy_artifact = run(args.historical, "legacy", legacy_packet, "produce", "produce-legacy")
trial_artifact = run(args.provisional, "trial", trial_packet, "produce", "produce-trial")
assert legacy_artifact["artifact"] == digest(legacy_packet / "mapped.aot")
assert trial_artifact["artifact"] == digest(trial_packet / "mapped.aot")
wire = run(args.historical, "legacy", trial_packet, "historical-wire", "historical-wire")
assert wire == {"wire": "Incompatible"}

legacy, stock = history(args.historical, "legacy", legacy_packet, "historical-legacy")
patched, same_grammar = history(args.provisional, "legacy", legacy_packet, "provisional-legacy")
trial, newer = history(args.provisional, "trial", trial_packet, "provisional-trial")
assert stock["install"]["profile"] != same_grammar["install"]["profile"]
assert same_grammar["install"]["profile"] != newer["install"]["profile"]
for stage in ("install", "funded", "exactControl", "retry", "cold"):
    for field in ("frontier", "effects", "occurrences"):
        assert stock[stage][field] == same_grammar[stage][field] == newer[stage][field]
    if stage == "cold":
        for field in ("raw", "whole"):
            assert stock[stage]["result"][field] == same_grammar[stage]["result"][field]
    else:
        assert stock[stage]["result"] == same_grammar[stage]["result"]

crossed = {}
for label, binary, grammar, packet, db, before in (
    ("historical-on-trial", args.historical, "legacy", legacy_packet, trial, newer),
    ("provisional-legacy-on-history", args.provisional, "legacy", legacy_packet, legacy, stock),
    ("provisional-trial-on-history", args.provisional, "trial", trial_packet, legacy, stock),
    ("provisional-legacy-on-trial", args.provisional, "legacy", legacy_packet, trial, newer),
    ("provisional-trial-on-provisional-legacy", args.provisional, "trial", trial_packet, patched, same_grammar),
):
    original = database_files(db)
    assert set(original) == {""}
    signature = run(binary, grammar, packet, "wrong-store", f"{label}-signature", db)
    assert signature["store"] == "SignatureMismatch"
    adapter = run(binary, grammar, packet, "wrong-adapter", f"{label}-adapter", db,
                  store_profile=before["cold"]["profile"])
    assert adapter == {"adapter": "incompatible native publication open mode"}
    assert database_files(db) == original
    crossed[label] = {**signature, **adapter, "unchanged": original[""]}

report = {
    "binary": {"historical": digest(args.historical), "provisional": digest(args.provisional)},
    "artifacts": {"legacy": legacy_artifact, "trial": trial_artifact},
    "historicalWire": wire,
    "historical": stock,
    "provisionalLegacy": same_grammar,
    "provisionalTrial": newer,
    "crossed": crossed,
}
def comparable(report):
    # Compare stable observations across independent databases. The run above
    # already compares the live tokens and transition digests within each pair.
    report = json.loads(json.dumps(report))
    report.pop("binary")
    for history in ("historical", "provisionalLegacy", "provisionalTrial"):
        for stage in report[history].values():
            stage["head"].pop("heap")
            stage["proof"]["expected"].pop("heap")
            stage["proof"]["committed"].pop("heap")
            stage["proof"].pop("transition")
            if "before" in stage["result"]:
                stage["result"]["before"].pop("heap")
    for refusal in report["crossed"].values():
        refusal.pop("unchanged")
    return report


if args.expected:
    assert comparable(report) == comparable(json.loads(args.expected.read_text()))

(args.out / "observations.json").write_text(json.dumps(report, indent=2) + "\n")
print("Verified historical and provisional SQLite histories, retained callable, exact retry and fences.")
