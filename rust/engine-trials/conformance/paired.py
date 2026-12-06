"""Run a deterministic strict-Script selection on both trial adapters."""

import argparse
import concurrent.futures
import hashlib
import json
from collections import defaultdict
from pathlib import Path
import struct
import subprocess

PIN = "380d42b73e4b386bdd4364655ca130b03c3ba735"
TREE_DIGEST = "2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0"
SCRIPT_LIMIT = 65536
ASSIGNMENT = '''Test262Error.prototype.toString = function () {
  return "Test262Error: " + this.message;
};'''
DEFINE_OWN = '''Object.defineProperty(Test262Error.prototype, "toString", {
  value: function () { return "Test262Error: " + this.message; },
  writable: true, enumerable: true, configurable: true
});'''
# Include explicit named controls whether or not selected by the hash sample.
EXTRA = ("test/built-ins/Map/prototype/clear/", "test/built-ins/FinalizationRegistry/")
ARMS = ("pig-original", "iron-original", "pig-own", "iron-own", "iron-unlocked")
OPTIONAL_ARMS = ("iron-loose",)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def strict_source(source):
    if source.startswith(b"\xef\xbb\xbf"):
        source = source[3:]
    if source.startswith(b"#!"):
        first, newline, rest = source.partition(b"\n")
        if newline:
            return first + newline + b'"use strict";\n' + rest
    return b'"use strict";\n' + source


def stratum(entry):
    parts = entry["path"].split("/")
    area = "/".join(parts[1:3])
    if parts[1] == "language" and parts[2] in ("expressions", "statements"):
        area = "/".join(parts[1:4])
    elif parts[1] == "built-ins" and parts[2] in ("Array", "Object", "Promise", "String"):
        area = "/".join(parts[1:4])
    kind = entry.get("negative", {}).get("phase", "positive")
    if "async" in entry["flags"]:
        kind = "async-" + kind
    return area, kind


def select(inventory, cap):
    assert inventory["corpusRevision"] == PIN
    assert inventory["corpusTreeSha256"] == TREE_DIGEST
    assert inventory["scriptProfile"] == 69
    strata = defaultdict(list)
    for entry in inventory["cases"]:
        if entry["outcome"] == "unexecuted" and entry["variant"] == "strict":
            strata[stratum(entry)].append(entry)
    sample = {}
    for entries in strata.values():
        entries.sort(key=lambda e: sha(e["path"].encode("utf-8")))
        for entry in entries[:cap] if cap else entries:
            sample[entry["path"]] = entry
        for entry in entries:
            if entry["path"].startswith(EXTRA):
                sample[entry["path"]] = entry
    return sorted(sample.values(), key=lambda e: e["path"])


def verdict(reply, negative, is_async):
    status = reply["status"]
    phase = reply.get("phase")
    if status in ("timed-out", "engine-error", "resource", "unimplemented", "harness-error"):
        return status
    if phase and phase not in ("parse", "runtime"):
        return "harness-error"
    if negative:
        return "passed" if (
            status == "throw" and phase == negative["phase"] and
            reply.get("type") == negative["type"]
        ) else "failed"
    if status == "normal" and (not is_async or reply.get("asyncComplete") is True):
        return "passed"
    return "failed"


def pig_run(args, source, harness, is_async=False, negative=None):
    request = {
        "source": source.decode("utf-8"),
        "harness": [script.decode("utf-8") for script in harness],
        "async": is_async,
        "scriptProfile": 69,
    }
    if negative:
        request["negativePhase"] = negative["phase"]
    command = [str(args.pig), f"--fuel={args.fuel}"]
    reply = child(command, json.dumps(request).encode("utf-8"), args.timeout)
    if isinstance(reply, dict):
        return reply
    try:
        record = json.loads(reply)
    except ValueError:
        return {"status": "engine-error", "detail": reply[:240]}
    detail = record.get("detail", "")
    if detail == "source limit" and len(source) > SCRIPT_LIMIT:
        record.update(status="resource", phase="parse")
    if detail in ("artifact limit", "fuel exhausted") or detail.startswith("resource exhausted:"):
        record.update(status="resource")
    return record


def child(command, payload, timeout):
    try:
        result = subprocess.run(command, input=payload, capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return {"status": "timed-out"}
    if result.returncode != 0:
        return {
            "status": "engine-error", "exit": result.returncode,
            "detail": result.stderr.decode("utf-8", errors="replace")[:240],
        }
    return result.stdout.decode("utf-8", errors="replace").rstrip("\n")


def iron_run(args, source, harness, is_async=False, negative=None, locked=True, loose=False):
    command = [str(args.iron)]
    if locked:
        command.append("--locked")
    if loose:
        command.append("--loose-helpers")
    if is_async:
        command.append("--async")
    if negative and negative["phase"] == "parse":
        command.append("--parse")
    payload = b"".join(
        struct.pack("<I", len(script)) + script for script in (source, *harness)
    )
    reply = child(command, payload, args.timeout)
    if isinstance(reply, dict):
        return reply
    fields = reply.split("\t", maxsplit=3)
    if len(fields) != 4:
        return {"status": "engine-error", "detail": reply[:240]}
    status, phase, kind, detail = fields
    return {
        "status": status, "phase": phase, "type": kind or None, "detail": detail,
        "asyncComplete": kind == "async-complete",
    }


def harness_for(args, entry):
    negative = entry.get("negative")
    is_async = "async" in entry["flags"]
    if negative and negative["phase"] == "parse":
        return [], [], []
    names = ["assert.js", "sta.js"]
    if is_async:
        names.append("doneprintHandle.js")
    names.extend(entry.get("includes", ()))
    scripts = [(args.corpus / "harness" / name).read_bytes() for name in names]
    diagnostic = list(scripts)
    assignment = ASSIGNMENT.encode()
    assert diagnostic[1].count(assignment) == 1
    diagnostic[1] = diagnostic[1].replace(assignment, DEFINE_OWN.encode())
    if getattr(args, "portable_property_helper", False):
        for index, name in enumerate(names):
            if name == "propertyHelper.js":
                original = b"Function.prototype.call.bind"
                assert diagnostic[index].count(original) == 5
                diagnostic[index] = diagnostic[index].replace(
                    original, b"Object.getPrototypeOf(function () {}).call.bind"
                )
    return names, scripts, diagnostic


def run_case(args, entry):
    path = entry["path"]
    original = (args.corpus / path).read_bytes()
    source = strict_source(original)
    negative = entry.get("negative")
    is_async = "async" in entry["flags"]
    names, upstream, diagnostic = harness_for(args, entry)
    outcomes = {}
    parse_results = {}
    for arm in args.arms:
        harness = diagnostic if arm.endswith("-own") else upstream
        runner = pig_run if arm.startswith("pig-") else iron_run
        kwargs = {
            "locked": arm != "iron-unlocked",
            "loose": arm == "iron-loose",
        } if runner is iron_run else {}
        if runner in parse_results:
            reply = parse_results[runner]
        else:
            reply = runner(args, source, harness, is_async, negative, **kwargs)
            if negative and negative["phase"] == "parse":
                parse_results[runner] = reply
        result = verdict(reply, negative, is_async)
        outcomes[arm] = {"outcome": result, "reply": reply}
    return {
        "path": path, "variant": "strict", "stratum": stratum(entry),
        "originalSha256": sha(original), "bodySha256": sha(source),
        "bodyBytes": len(source), "negative": negative, "async": is_async,
        "harness": list(zip(names, map(sha, upstream), map(sha, diagnostic))),
        "outcomes": outcomes,
    }


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", type=Path, required=True)
    parser.add_argument("--inventory", type=Path, required=True)
    parser.add_argument("--pig", type=Path, required=True)
    parser.add_argument("--iron", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--per-stratum", type=int, default=8, help="0 for full strict selection")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--timeout", type=float, default=5)
    parser.add_argument("--fuel", type=int, default=1_000_000)
    parser.add_argument("--arms", nargs="+", default=ARMS, choices=ARMS + OPTIONAL_ARMS)
    parser.add_argument("--prefix", default="")
    parser.add_argument("--portable-property-helper", action="store_true")
    args = parser.parse_args()
    if args.portable_property_helper and not set(args.arms) <= {"pig-own", "iron-own"}:
        parser.error("--portable-property-helper requires --arms pig-own and/or iron-own")
    return args


def main():
    args = parse_args()
    inventory = json.loads(args.inventory.read_text())
    cases = [e for e in select(inventory, args.per_stratum) if e["path"].startswith(args.prefix)]
    if args.portable_property_helper:
        cases = [e for e in cases if "propertyHelper.js" in e.get("includes", ())]
    header = {
        "corpus": PIN, "corpusTreeSha256": TREE_DIGEST,
        "selected": len(cases), "perStratum": args.per_stratum,
        "arms": args.arms, "pigSha256": sha(args.pig.read_bytes()),
        "ironSha256": sha(args.iron.read_bytes()), "timeout": args.timeout,
        "fuel": args.fuel, "ironComputronInterval": 50_000_000,
        "prefix": args.prefix,
    }
    if args.portable_property_helper:
        header["portablePropertyHelper"] = True
    with args.report.open("w", encoding="utf-8", buffering=1) as report:
        print(json.dumps(header), file=report)
        with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
            for case in pool.map(lambda e: run_case(args, e), cases):
                print(json.dumps(case), file=report)


if __name__ == "__main__":
    main()
