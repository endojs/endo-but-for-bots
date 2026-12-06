#!/usr/bin/env python3
"""Run frozen artifact admission vectors against one loader executable."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent / "vectors"
EXPECTED_FIELDS = ("verdict", "executed", "result", "canonical_sha256")


def code_units(value):
    return value.encode("utf-16-le", "surrogatepass").hex()


def arguments(case, artifact):
    authority = case.get("authority")
    if authority is None:
        return ["admit", artifact]
    binding = authority["binding"]
    if binding is None:
        association = ["-"] * 4
    else:
        association = [
            binding["artifact_sha256"], str(binding["context"]), str(binding["entry"]),
            code_units(binding["source"]),
        ]
    targets = ",".join(map(str, authority["grant_targets"]))
    request = authority["request"]
    return [
        "map", artifact, *association, targets, str(request["context"]),
        str(request["entry"]), str(request["target"]), code_units(request["source"]),
    ]


def expected_result(case):
    return {name: case[name] for name in EXPECTED_FIELDS if name in case}


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate response key {key!r}")
        result[key] = value
    return result


def check(case, binary, timeout):
    artifact = ROOT / case["artifact"]
    data = artifact.read_bytes()
    if hashlib.sha256(data).hexdigest() != case["artifact_sha256"]:
        raise ValueError(f"frozen artifact digest mismatch: {artifact.name}")

    with tempfile.TemporaryDirectory(prefix="ih-aot-admission-") as directory:
        copy = Path(directory) / "input.aot"
        copy.write_bytes(data)
        reply = subprocess.run(
            [str(binary), *arguments(case, copy.name)], cwd=directory,
            stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout, check=False,
        )
        if not copy.is_file() or copy.read_bytes() != data:
            raise ValueError("loader modified input artifact")
        if list(Path(directory).iterdir()) != [copy]:
            raise ValueError("loader created files in isolated working directory")

    if reply.returncode != 0:
        raise ValueError(f"exit {reply.returncode}; stderr={reply.stderr[:500]!r}")
    if len(reply.stdout.splitlines()) != 1:
        raise ValueError(f"expected one response line, got {reply.stdout[:500]!r}")
    actual = json.loads(reply.stdout.decode("utf-8"), object_pairs_hook=unique_object)
    if not isinstance(actual, dict) or any(isinstance(v, (list, dict)) for v in actual.values()):
        raise ValueError("expected a JSON object with scalar fields")
    expected = expected_result(case)
    for name, value in expected.items():
        observed = actual.get(name)
        if type(observed) is not type(value) or observed != value:
            raise ValueError(f"expected {name}={value!r}, got {observed!r}")
    for name in set(EXPECTED_FIELDS) - expected.keys():
        if name == "canonical_sha256" and expected["executed"] and name in actual:
            if actual[name] != case["artifact_sha256"]:
                raise ValueError("canonical digest differs from supplied canonical bytes")
        elif name in actual:
            raise ValueError(f"unexpected {name} on this verdict")
    return actual


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("loader", type=lambda value: Path(value).resolve(strict=True))
    parser.add_argument("--case", action="append", help="Run only this case ID. May be repeated.")
    parser.add_argument("--timeout", type=float, default=10)
    args = parser.parse_args()
    cases = json.loads((ROOT / "manifest.json").read_text(encoding="ascii"))
    if args.case:
        unknown = set(args.case) - {case["id"] for case in cases}
        if unknown:
            parser.error(f"unknown cases: {', '.join(sorted(unknown))}")
        cases = [case for case in cases if case["id"] in args.case]

    failed = 0
    for case in cases:
        try:
            actual = check(case, args.loader, args.timeout)
        except (OSError, ValueError, subprocess.TimeoutExpired) as error:
            failed += 1
            print(f"FAIL {case['id']} {error}")
        else:
            print(f"PASS {case['id']} {json.dumps(actual, sort_keys=True)}")
    print(f"{len(cases) - failed}/{len(cases)} passed")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
