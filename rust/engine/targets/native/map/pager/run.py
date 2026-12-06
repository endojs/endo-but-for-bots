#!/usr/bin/env python3
"""Build and run the ordinary and pager-observed M4R1 release matrices."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys


HERE = Path(__file__).resolve().parent
FIXTURE = "rust/endo/tests/ironhorse_reference_wake.rs"
BASE = "b466779567e884e5e0d09f58f9c26e7d74997c9c"
STARTUP = HERE.parent / "startup/run.py"
SPEC = importlib.util.spec_from_file_location("startup_run", STARTUP)
startup = importlib.util.module_from_spec(SPEC)
sys.path.insert(0, str(STARTUP.parent))
SPEC.loader.exec_module(startup)
sys.path.remove(str(STARTUP.parent))
startup.BASE = BASE
from cc import AMALGAMATION, once


def instrument_fixture(source):
    # Confine harness changes to the disposable test. In particular, the VM
    # source fingerprint and store connection settings are identical in both arms.
    source = once(source, "use serde_json::{json, Value};",
                  "use serde_json::{json, Value};\nuse sha2::{Digest, Sha256};")
    begin = source.index("fn child(")
    end = source.index("fn run(", begin)
    child = source[begin:end]
    child = once(child, "    let started = Instant::now();",
                 '    if case != "seed" {\n'
                 '        eprintln!("PG1 phase begin");\n'
                 '    }\n'
                 "    let started = Instant::now();")
    for anchor, phase in (
        ("let store = SqliteHeapStore::open_reference_publication(path", "open"),
        ("store.start_trial_read_trace();", "attach"),
        ("let receipt = machine.deliver(input, case", "deliver"),
        ("assert_eq!(machine.committed_metadata().unwrap().frontier, input - 1);",
         "metadata_before"),
        ("machine.publish([input as u8; 16]", "publish"),
        ("let meta = machine.committed_metadata().unwrap();", "metadata_after"),
        ("let store = machine.into_store();", "detach"),
        ("let batch = store", "proof"),
        ("store.close().unwrap();\n    let elapsed", "close"),
        ("let elapsed = started.elapsed();", "end"),
    ):
        anchor = "    " + anchor
        child = once(child, anchor, f'    eprintln!("PG1 phase {phase}");\n' + anchor)
    source = source[:begin] + child + source[end:]

    source = once(source, "        .env(\"IH_M4R_CASE\", case)",
                  '        .env("IH_M4R_CASE", case)\n'
                  '        .envs((case != "seed").then_some(("IH_PG1_CHILD", "1")))')
    source = once(source, "    let out = String::from_utf8(result.stdout).unwrap();", """
    let diagnostics = String::from_utf8(result.stderr).unwrap();
    if case != "seed" {
        for line in diagnostics.lines() {
            assert!(line.starts_with("PG1 "), "unexpected diagnostic: {line}");
            println!("{line}");
        }
        println!("PG1 done");
    } else {
        assert!(
            diagnostics.is_empty(),
            "seed emitted diagnostics: {diagnostics}"
        );
    }
    let out = String::from_utf8(result.stdout).unwrap();""".lstrip("\n"))
    return once(source, "            let mut r = run(&path, size, case).unwrap();", """            let mut hash = Sha256::new();
            for ext in ["sqlite", "sqlite-wal", "sqlite-journal"] {
                hash.update(ext.as_bytes());
                let file = path.with_extension(ext);
                if file.exists() {
                    let mut file = std::fs::File::open(file).unwrap();
                    hash.update(file.metadata().unwrap().len().to_be_bytes());
                    std::io::copy(&mut file, &mut hash).unwrap();
                }
            }
            println!("PG1 child {size} {case} {:x}", hash.finalize());
            let mut r = run(&path, size, case).unwrap();""")


def run(folder):
    compiler = shutil.which("cc")
    startup.require(compiler and platform.system() in ("Darwin", "Linux"),
                    "requires a Unix SQLite VFS and cc")
    sdk = startup.ROOT / "c/moddable"
    expected_sdk = startup.command(["git", "ls-tree", BASE, "c/moddable"]).split()[2]
    startup.require(startup.command(["git", "rev-parse", "HEAD"], sdk) == expected_sdk
                    and not startup.command(["git", "status", "--porcelain"], sdk),
                    "Moddable checkout differs from the pinned SDK")
    info = {
        "base": BASE,
        "moddable": expected_sdk,
        "platform": platform.platform(),
        "rustc": startup.command(["rustc", "+1.91.1", "-vV"]),
        "cargo": startup.command(["cargo", "+1.91.1", "-vV"]),
        "build": startup.COMMAND,
        "test": startup.TEST,
        "workflow": startup.digest(startup.NATIVE / "workflow.py"),
        "startupRunner": startup.digest(STARTUP),
        "registry": startup.digest(startup.NATIVE.parents[1] / "spec/registries/native-wake-startup.md"),
        "options": {k: v for k, v in os.environ.items()
                    if k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER",
                             "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_TARGET", "CFLAGS",
                             "CXXFLAGS", "CXX", "AR", "LDFLAGS", "SDKROOT",
                             "MACOSX_DEPLOYMENT_TARGET", "LIBSQLITE3_FLAGS")
                    or k.startswith(("CARGO_PROFILE_", "SQLITE_"))},
        "generated": {path: startup.digest(startup.ROOT / path)
                      for path in sorted(startup.workflow.DELIVERY_GENERATED)},
        "sqliteSource": AMALGAMATION,
        "compiler": startup.command([compiler, "--version"]),
        "pagerInputs": {name: startup.digest(HERE / name)
                        for name in ("run.py", "cc.py", "probe.c")},
    }
    folder.mkdir()
    source = folder / "source"
    startup.prepare(source)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("IH_M4R_", "IH_PG1_"))}
    startup.require(not any(k == "CC" or k.startswith(("CC_", "TARGET_CC", "HOST_CC"))
                            for k in env), "use the default C compiler in both builds")
    env.update(CARGO_TARGET_DIR=str(folder / "target"), CARGO_NET_OFFLINE="true",
               RUST_MIN_STACK="33554432")

    print("Running the uninstrumented release matrix", flush=True)
    info["normal"] = startup.run_probe(source, folder / "normal", env)
    fixture = source / FIXTURE
    fixture.write_text(instrument_fixture(fixture.read_text()))
    info["fixtureObserved"] = startup.digest(fixture)
    print("Running the release matrix with SQLite observation", flush=True)
    env.update(CC=str(HERE / "cc.py"), IH_PG1_CC=compiler, IH_PG1_BUILD=str(folder))
    info["observer"] = startup.run_probe(source, folder / "observer", env)
    observed = folder / "sqlite3.observed.c"
    startup.require(observed.is_file(), "SQLite was not built from the instrumented amalgamation")
    info["sqliteObserved"] = startup.digest(observed)
    startup.require(info["normal"]["features"] == info["observer"]["features"],
                    "release features changed")
    startup.write(folder / "manifest.json", info)


def verify(folder):
    info = json.loads((folder / "manifest.json").read_text())
    startup.require(info["base"] == BASE and info["sqliteSource"] == AMALGAMATION
                    and info["build"] == startup.COMMAND and info["test"] == startup.TEST,
                    "unexpected release inputs")
    for name in ("run.py", "cc.py", "probe.c"):
        startup.require(startup.digest(HERE / name) == info["pagerInputs"][name],
                        f"{name} changed")
    for mode in ("normal", "observer"):
        item = info[mode]
        for key, name in (("raw", "raw.log"), ("cargo", "build.jsonl"),
                          ("diagnostics", "build.log")):
            startup.require(startup.digest(folder / mode / name) == item[key],
                            f"{mode}: {name} changed")
        _, features = startup.artifacts(folder / mode, item["source"])
        startup.require(features == item["features"], f"{mode}: features changed")
        binary = folder / mode / startup.TARGET
        if binary.is_file():
            startup.require(startup.digest(binary) == item["binary"],
                            f"{mode}: executable changed")
    startup.require(info["normal"]["features"] == info["observer"]["features"]
                    and info["normal"]["binary"] != info["observer"]["binary"],
                    "invalid release pair")
    subprocess.run([sys.executable, "-B", HERE / "check.py",
                    folder / "normal/raw.log", folder / "observer/raw.log"], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="directory for paired evidence")
    parser.add_argument("--verify", action="store_true", help="check retained logs and derive totals")
    args = parser.parse_args()
    action = verify if args.verify else run
    action(args.output.resolve())
