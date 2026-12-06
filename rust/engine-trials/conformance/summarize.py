"""Summarize the full paired run and optionally write a compact verdict matrix."""

import argparse
from collections import Counter, defaultdict
import gzip
import io
import json
from pathlib import Path
import re

from paired import select


def normalized_outcome(result):
    # The stock PigIron adapter uses this same detail for several compiler
    # ceilings, including an 8,192-token cap below the byte limit.
    if result["reply"].get("detail") == "source limit":
        return "resource"
    return result["outcome"]


def reason(case, arm):
    result = case["outcomes"][arm]
    outcome, reply = normalized_outcome(result), result["reply"]
    phase, kind, detail = reply.get("phase"), reply.get("type"), reply.get("detail", "")
    if outcome == "harness-error":
        helper = re.match(r"harness(?: script |\-)(\d+)", detail if not phase else phase)
        if helper:
            index = int(helper[1])
            names = [h[0] for h in case["harness"]]
            name = names[index] if index < len(names) else f"helper-{index}"
            if kind is None:
                match = re.search(r'"type":"([^"]+)"', detail)
                kind = match[1] if match else None
            if kind:
                return f"{name}:{kind}"
            for label in ("source limit", "artifact limit", "unimplemented"):
                if label in detail:
                    return f"{name}:{label}"
            return name
        return phase or "compile-or-adapter"
    if outcome == "resource":
        return detail if len(detail) <= 96 else detail[:96]
    if outcome == "failed":
        if reply["status"] == "throw":
            return f"{phase}:{kind or 'other-throw'}"
        if phase == "parse":
            return "unexpected-parse-success"
        if case["async"] and reply.get("asyncComplete") is not True:
            return "missing-async-completion"
        return "unexpected-completion"
    if outcome == "unimplemented":
        return phase or "unknown-phase"
    return ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("--matrix", type=Path)
    parser.add_argument("--inventory", type=Path)
    parser.add_argument("--allow-partial", action="store_true")
    args = parser.parse_args()
    with args.input.open() as raw:
        header = json.loads(next(raw))
        cases = [json.loads(line) for line in raw if line.endswith("\n") or not args.allow_partial]
    assert len(cases) == header["selected"] or args.allow_partial
    paths = {(case["path"], case["variant"]) for case in cases}
    assert len(cases) == len(paths)
    if args.inventory:
        selection = select(json.loads(args.inventory.read_text()), header["perStratum"])
        if header.get("portablePropertyHelper"):
            selection = [e for e in selection if "propertyHelper.js" in e.get("includes", ())]
        expected = {(e["path"], e["variant"]) for e in selection if e["path"].startswith(header["prefix"])}
        assert len(expected) == header["selected"]
        assert paths == expected or (args.allow_partial and paths <= expected)
    arms = header["arms"]
    by_area = {a: defaultdict(Counter) for a in arms}
    by_kind = {a: defaultdict(Counter) for a in arms}
    reasons = {a: defaultdict(Counter) for a in arms}
    paired = defaultdict(Counter)
    application_subsets = {a: defaultdict(Counter) for a in arms}
    matrix = [["path", "variant", "kind", *arms]]
    for case in cases:
        path_parts = case["path"].split("/")
        area = path_parts[1]
        if case["negative"]:
            kind = case["negative"]["phase"] + "-negative"
        else:
            kind = "positive-async" if case["async"] else "positive-sync"
        pairs = (("pig-original", "iron-original"), ("pig-own", "iron-own"))
        for left, right in pairs:
            if left in arms and right in arms:
                l = case["outcomes"][left]["outcome"] == "passed"
                r = case["outcomes"][right]["outcome"] == "passed"
                bucket = ("both" if l and r else
                          "pig-only" if l else "iron-only" if r else "neither")
                paired[left, right, "all"][bucket] += 1
                paired[left, right, kind][bucket] += 1
                paired[left, right, area][bucket] += 1
        row = [case["path"], case["variant"], kind]
        for arm in arms:
            outcome = normalized_outcome(case["outcomes"][arm])
            why = reason(case, arm)
            by_area[arm][area][outcome] += 1
            by_kind[arm][kind][outcome] += 1
            if why:
                reasons[arm][outcome][why] += 1
            if area == "built-ins":
                application_subsets[arm][path_parts[2]][outcome] += 1
            row.append(f"{outcome}/{why}" if why else outcome)
        matrix.append(row)
    if args.matrix:
        assert len(cases) == header["selected"]
        with args.matrix.open("wb") as file:
            with gzip.GzipFile(filename="", fileobj=file, mode="wb", mtime=0) as compressed:
                with io.TextIOWrapper(compressed, encoding="utf-8") as output:
                    for row in matrix:
                        print("\t".join(row), file=output)
    print(json.dumps({
        "run": header, "completed": len(cases),
        "outcomes": {arm: sum(by_area[arm].values(), Counter()) for arm in arms},
        "areas": by_area, "testKinds": by_kind, "builtIns": application_subsets,
        "reasons": reasons, "paired": {"/".join(k): v for k, v in paired.items()},
    }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
