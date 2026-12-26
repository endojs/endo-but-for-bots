#!/usr/bin/env python3
"""Supplemental test profiles: fetch, build and grade them on Iron Horse.

The profiles are other engines' and libraries' own suites (profiles/README.md).
They are informational: the nightly sweep reports each profile's grade in its
own summary rows and never fails on them.

  profiles.py fetch --cache DIR [--offline] [PROFILE ...]
      Fetch every pinned file of each profile (profiles/manifest.tsv) into
      DIR/<profile>/<path>, refusing any whose SHA-256 differs from its pin.
      A file already present with the pinned digest is not fetched again;
      with --offline a missing file is an error instead.

  profiles.py build --cache DIR --out DIR [PROFILE ...]
      Write each adapted profile as a test262-shaped tree, OUT/<profile>/,
      whose test/<profile>/ holds one raw case per upstream script: the
      profile's shim.js, its helper files, the unmodified script, then the
      profile's epilogue.js, which turns a failure the suite's own runner
      would have read after the script into a throw.

  profiles.py run --out DIR --endot-ih BIN --report DIR [--jobs N] [PROFILE ...]
      Run each built profile through endot-ih on Iron Horse alone (no XS
      oracle) and grade it against profiles/<profile>/known-failures.txt.
      Writes REPORT/<profile>.yaml, REPORT/<profile>.log, and
      REPORT/summary.md and summary.json, one row per profile. Exits 0
      whatever the grades are: the rows carry each profile's status.

With no PROFILE, every profile in profiles/profiles.tsv is meant; fetch takes
every profile in the manifest, adapted or not.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.parse
import urllib.request
from pathlib import Path

import generated

CRATE = Path(__file__).resolve().parent.parent
PROFILES = CRATE / "profiles"
RAW = "https://raw.githubusercontent.com/{project}/{revision}/{path}"


def fail(message):
    print(f"profiles: {message}", file=sys.stderr)
    sys.exit(2)


def read_tsv(path):
    rows = []
    for line in path.read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        rows.append(line.split("\t"))
    return rows


def manifest():
    pins = {}
    for row in read_tsv(PROFILES / "manifest.tsv"):
        if len(row) != 5 or not re.fullmatch(r"[0-9a-f]{64}", row[4]):
            fail(f"bad manifest row: {row!r}")
        profile, project, revision, path, digest = row
        if path.startswith("/") or ".." in path.split("/"):
            fail(f"unsafe manifest path: {path}")
        pins.setdefault(profile, []).append(
            {"project": project, "revision": revision, "path": path, "sha256": digest}
        )
    return pins


def profiles():
    """profiles.tsv: name, tier, adapter, title, cases (a regular expression
    over manifest paths), helpers (comma-separated manifest paths)."""
    table = {}
    for row in read_tsv(PROFILES / "profiles.tsv"):
        if len(row) != 6:
            fail(f"bad profiles.tsv row: {row!r}")
        name, tier, adapter, title, cases, helpers = row
        table[name] = {
            "name": name,
            "tier": tier,
            "adapter": adapter,
            "title": title,
            "cases": re.compile(cases),
            "helpers": [h for h in helpers.split(",") if h and h != "-"],
        }
    return table


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def select(names, known, what):
    for name in names:
        if name not in known:
            fail(f"unknown {what}: {name}")
    return names or list(known)


def fetch(args):
    pins = manifest()
    cache = Path(args.cache)
    status = 0
    for profile in select(args.profiles, pins, "profile"):
        fetched = 0
        for pin in pins[profile]:
            target = cache / profile / pin["path"]
            if target.is_file() and sha256(target) == pin["sha256"]:
                continue
            if args.offline:
                print(f"{profile}: missing {pin['path']}", file=sys.stderr)
                status = 1
                continue
            url = RAW.format(
                project=pin["project"],
                revision=pin["revision"],
                path=urllib.parse.quote(pin["path"]),
            )
            target.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as part:
                try:
                    with urllib.request.urlopen(url, timeout=60) as response:
                        for block in iter(lambda: response.read(1 << 20), b""):
                            part.write(block)
                except OSError as error:
                    os.unlink(part.name)
                    print(f"{profile}: {url}: {error}", file=sys.stderr)
                    status = 1
                    continue
            actual = sha256(part.name)
            if actual != pin["sha256"]:
                os.unlink(part.name)
                print(
                    f"{profile}: {pin['path']}: SHA-256 {actual}, pinned {pin['sha256']}",
                    file=sys.stderr,
                )
                status = 1
                continue
            os.replace(part.name, target)
            fetched += 1
        print(f"{profile}: {len(pins[profile])} pinned files, {fetched} fetched")
    return status


FRONTMATTER = """/*---
description: {profile} supplemental profile, {path} at {project}@{revision}
flags: [raw]
---*/
"""

GENERATED_FRONTMATTER = """/*---
description: {profile} supplemental profile, generated from {sources}
flags: [{flags}]
{negative}---*/
"""

# A raw case carries its own harness; endot-ih only requires that the profile
# root look like a test262 checkout.
STA = "// Supplemental profiles are raw cases; see profiles/README.md.\n"


# A script whose first statement is a "use strict" directive keeps it: the
# directive is hoisted above the shim, so the whole case runs strict.
STRICT = re.compile(r"""^(?:\s+|//[^\n]*\n|/\*.*?\*/)*(['"])use strict\1""", re.DOTALL)


def chakra_expected(cache, path, text, pins):
    """ChakraCore: the stdout baseline beside the script, if it has one."""
    baseline = path[: -len(".js")] + ".baseline"
    if baseline not in pins:
        return None
    return {"exact": (cache / baseline).read_text().replace("\r\n", "\n")}


DUKTAPE_BLOCK = re.compile(r"^/\*===\n(.*?)^===\*/", re.DOTALL | re.MULTILINE)


def duktape_expected(cache, path, text, pins):
    """Duktape: the concatenated /*=== ... ===*/ blocks."""
    return {"exact": "".join(DUKTAPE_BLOCK.findall(text))}


HERMES_CHECK = re.compile(r"^\s*//\s*(CHECK(?:-NEXT|-LABEL)?):[ \t]?(.*)$", re.MULTILINE)


def hermes_expected(cache, path, text, pins):
    """Hermes: the FileCheck directives, with --match-full-lines if every RUN
    line asks for it."""
    runs = [line for line in text.splitlines() if "RUN:" in line and "FileCheck" in line]
    checks = [[kind, pattern] for kind, pattern in HERMES_CHECK.findall(text)]
    if not checks:
        return None
    full = bool(runs) and all("--match-full-lines" in line for line in runs)
    return {"checks": checks, "fullLines": full}


EXPECTED = {
    "chakra": chakra_expected,
    "duktape": duktape_expected,
    "hermes": hermes_expected,
}

LIBJS_TEST = re.compile(r"""^\s*test\(\s*"((?:[^"\\]|\\.)*)"\s*,""", re.MULTILINE)


def libjs_callbacks(text):
    """LibJS: the message of each test() call, in source order, which is the
    order the script calls them in."""
    return [json.loads(f'"{message}"') for message in LIBJS_TEST.findall(text)]


# Script profiles graded per callback rather than per script.
CALLBACKS = {
    "libjs": libjs_callbacks,
}


def write_generated(name, profile, pins, cache, root, extra=False):
    """Write the cases a generator in generated.py makes from the profile's
    pinned files (profiles/README.md § Generated profiles)."""
    by_path = {pin["path"]: pin for pin in pins.get(name, [])}
    files = {}
    for path, pin in by_path.items():
        source = cache / name / path
        if not source.is_file() or sha256(source) != pin["sha256"]:
            fail(f"{name}: {path} is missing or unpinned in {cache}; fetch first")
        if profile["cases"].search(path) or path in profile["helpers"] or extra:
            files[path] = source.read_text()
    generator = (generated.EXTRAS if extra else generated.GENERATORS)[name]
    cases = generator(files)
    checks = (PROFILES / "checks.js").read_text()
    epilogue = (PROFILES / "checks-epilogue.js").read_text()
    pin = next(iter(by_path.values()))
    matching = ", ".join(sorted(p for p in files if profile["cases"].search(p)))
    for case in cases:
        sources = f"{case.source or matching} at {pin['project']}@{pin['revision']}"
        negative = ""
        if case.negative:
            negative = "negative:\n" + "".join(f"  {k}: {v}\n" for k, v in case.negative.items())
        text = GENERATED_FRONTMATTER.format(
            profile=name, sources=sources, flags=", ".join(case.flags), negative=negative
        )
        if "module" in case.flags:
            text += case.body
        else:
            text += checks + "\n;\n" + case.body + "\n;\n// --- epilogue\n" + epilogue
        path = root / "test" / name / case.path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
    return len(cases)


def build(args):
    pins = manifest()
    table = profiles()
    cache = Path(args.cache)
    out = Path(args.out)
    for name in select(args.profiles, table, "profile"):
        profile = table[name]
        if profile["adapter"] == "generated":
            root = out / name
            (root / "harness").mkdir(parents=True, exist_ok=True)
            for harness in ("sta.js", "assert.js"):
                (root / "harness" / harness).write_text(STA)
            print(f"{name}: {write_generated(name, profile, pins, cache, root)} cases")
            continue
        if profile["adapter"] not in ("script", "output"):
            print(f"{name}: adapter {profile['adapter']}, not built")
            continue
        by_path = {pin["path"]: pin for pin in pins.get(name, [])}
        for path in list(profile["helpers"]):
            if path not in by_path:
                fail(f"{name}: helper {path} is not pinned")
        root = out / name
        (root / "harness").mkdir(parents=True, exist_ok=True)
        for harness in ("sta.js", "assert.js"):
            (root / "harness" / harness).write_text(STA)
        shim_path = PROFILES / name / "shim.js"
        shim = shim_path.read_text() if shim_path.is_file() else ""
        epilogue_path = PROFILES / name / "epilogue.js"
        epilogue = epilogue_path.read_text() if epilogue_path.is_file() else ""
        if profile["adapter"] == "output":
            epilogue = (PROFILES / "output-epilogue.js").read_text()
        helpers = ""
        for path in profile["helpers"]:
            source = cache / name / path
            if not source.is_file() or sha256(source) != by_path[path]["sha256"]:
                fail(f"{name}: {path} is missing or unpinned in {cache}; fetch first")
            helpers += f"// --- {path}\n" + source.read_text() + "\n;\n"
        cases = 0
        for path, pin in sorted(by_path.items()):
            if path in profile["helpers"] or not profile["cases"].search(path):
                continue
            source = cache / name / path
            if not source.is_file() or sha256(source) != pin["sha256"]:
                fail(f"{name}: {path} is missing or unpinned in {cache}; fetch first")
            text = source.read_text()
            expected = ""
            if profile["adapter"] == "output":
                expectation = EXPECTED[name](cache / name, path, text, by_path)
                if expectation is None:
                    continue
                expected = f"var __profileExpected__ = {json.dumps(expectation)};\n"
            prologue = (
                FRONTMATTER.format(profile=name, **pin)
                + ('"use strict";\n' if STRICT.match(text) else "")
                + shim
                + "\n;\n"
                + expected
                + helpers
            )
            if name in CALLBACKS:
                # One case per callback: the whole script, then a check of
                # that callback's outcome alone.
                prelude = (PROFILES / name / "callback-prelude.js").read_text()
                check = (PROFILES / name / "callback-epilogue.js").read_text()
                for index, message in enumerate(CALLBACKS[name](text)):
                    slug = re.sub(r"[^a-z0-9]+", "-", message.lower()).strip("-")[:48]
                    case = root / "test" / name / path[: -len(".js")] / f"{index + 1:03}-{slug}.js"
                    case.parent.mkdir(parents=True, exist_ok=True)
                    case.write_text(
                        prologue
                        + f"// --- callback {index}: {json.dumps(message)}\n"
                        + f"var __callbackTarget__ = {index};\n"
                        + prelude
                        + f"\n;\n// --- {path}\n"
                        + text
                        + "\n;\n// --- epilogue\n"
                        + check
                    )
                    cases += 1
                continue
            case = root / "test" / name / path
            case.parent.mkdir(parents=True, exist_ok=True)
            case.write_text(
                prologue
                + f"// --- {path}\n"
                + text
                + ("\n;\n// --- epilogue\n" + epilogue if epilogue else "")
            )
            cases += 1
        if name in generated.EXTRAS:
            cases += write_generated(name, profile, pins, cache, root, extra=True)
        if cases == 0:
            fail(f"{name}: no cases matched")
        print(f"{name}: {cases} cases")
    return 0


KNOWN_HEADER = """# {profile} known failures: exact case:mode IDs, shrink-only
# (profiles/README.md). Generated by profiles.py run --update-known-failures.
"""


def run(args):
    table = profiles()
    out = Path(args.out)
    report = Path(args.report)
    report.mkdir(parents=True, exist_ok=True)
    rows = []
    for name in select(args.profiles, table, "profile"):
        profile = table[name]
        row = {"profile": name, "tier": profile["tier"], "title": profile["title"]}
        if profile["adapter"] not in ("script", "output", "generated"):
            row["status"] = f"adapter {profile['adapter']}"
            rows.append(row)
            continue
        root = out / name
        if not (root / "harness" / "sta.js").is_file():
            row["status"] = "not built"
            rows.append(row)
            continue
        known = PROFILES / name / "known-failures.txt"
        yaml = report / f"{name}.yaml"
        command = [
            args.endot_ih,
            "--no-oracle",
            "--test262-dir",
            str(root),
            "-o",
            str(yaml),
            "--grade",
            "normal",
            "--known-failures",
            str(known),
        ]
        if args.update_known_failures:
            command += ["--update-known-failures", str(known)]
        command.append(str(root / "test" / name))
        with open(report / f"{name}.log", "w") as log:
            completed = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT)
        if args.update_known_failures and known.is_file():
            # endot-ih names a test262 revision; a profile has none.
            lines = known.read_text().splitlines(keepends=True)
            lines = [line for line in lines if not line.startswith("#")]
            known.write_text(KNOWN_HEADER.format(profile=name) + "".join(lines))
        row["exit"] = completed.returncode
        row.update(grade_counts(yaml))
        row["status"] = "pass" if completed.returncode == 0 else "fail"
        rows.append(row)
    (report / "summary.json").write_text(json.dumps(rows, indent=2) + "\n")
    (report / "summary.md").write_text(summary(rows))
    sys.stdout.write(summary(rows))
    return 0


def grade_counts(yaml):
    """The spec grade's counts: the `total:` line of the report's `grade:`
    section, `{PASS: n, FAIL: n, XFAIL: n, XPASS: n, ...}`."""
    if not yaml.is_file():
        return {}
    in_grade = False
    for line in yaml.read_text().splitlines():
        if line.startswith("grade:"):
            in_grade = True
        elif in_grade and line and not line.startswith(" "):
            break
        elif in_grade and line.strip().startswith("total:"):
            return {
                key.lower(): int(value)
                for key, value in re.findall(r"([A-Z]+): (\d+)", line)
            }
    return {}


def summary(rows):
    lines = [
        "| Profile | Tier | Status | PASS | FAIL | XFAIL | XPASS |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for row in rows:
        cells = [str(row.get(key, "")) for key in ("pass", "fail", "xfail", "xpass")]
        lines.append(
            f"| {row['profile']} ({row['title']}) | {row['tier']} | {row['status']} | "
            + " | ".join(cells)
            + " |"
        )
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    p = commands.add_parser("fetch")
    p.add_argument("--cache", required=True)
    p.add_argument("--offline", action="store_true")
    p.add_argument("profiles", nargs="*")
    p = commands.add_parser("build")
    p.add_argument("--cache", required=True)
    p.add_argument("--out", required=True)
    p.add_argument("profiles", nargs="*")
    p = commands.add_parser("run")
    p.add_argument("--out", required=True)
    p.add_argument("--endot-ih", required=True)
    p.add_argument("--report", required=True)
    p.add_argument("--update-known-failures", action="store_true")
    p.add_argument("profiles", nargs="*")
    args = parser.parse_args()
    return {"fetch": fetch, "build": build, "run": run}[args.command](args)


if __name__ == "__main__":
    sys.exit(main())
