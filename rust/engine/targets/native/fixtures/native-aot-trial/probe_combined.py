#!/usr/bin/env python3
"""Observe compiler and artifact-producer outcomes for the frozen combined inputs."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile


FIXTURES = Path(__file__).resolve().parent
ENGINE = FIXTURES.parents[3]
NAMES = {
    "mapped": ("child", "homeProbe"),
    "trusted": ("seed", "prefix", "fulfill", "reject", "finish", "observe", "mappedReopen"),
}
ORDINARY_COMPILER = """
use ironhorse_compile::{compile_atoms_units_with_meter, Goal, ParseMeter};
use std::{env, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let input = fs::read(env::args_os().nth(1).expect("UTF-16LE input"))?;
    let n = input.chunks_exact(2);
    assert!(n.remainder().is_empty());
    let source: Vec<u16> = n.map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    let (code, symbols) = compile_atoms_units_with_meter(
        &source, Goal::Script, true, ParseMeter::new()
    ).map_err(|error| error.to_string())?;
    println!("{} {}", code.len(), symbols.len());
    Ok(())
}
"""


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def frozen_inputs():
    data = (FIXTURES / "combined-inputs.json").read_bytes()
    digest = next(
        line.split()[0]
        for line in (FIXTURES / "packet.sha256").read_text().splitlines()
        if line.split()[1] == "combined-inputs.json"
    )
    if sha256(data) != digest:
        raise ValueError("combined-inputs.json disagrees with packet.sha256")

    groups = json.loads(data)
    if groups.keys() != NAMES.keys() or any(
        groups[group].keys() != set(names) for group, names in NAMES.items()
    ):
        raise ValueError("incomplete combined input inventory")
    sources = [
        (group, name, groups[group][name].encode("utf-16le"))
        for group, names in NAMES.items()
        for name in names
    ]
    if len({source for _, _, source in sources}) != len(sources):
        raise ValueError("combined sources must all be distinct")
    return digest, sources


def build_probes(scratch, target):
    subprocess.run(
        [
            "cargo", "build", "--locked", "--offline", "--target-dir", str(target),
            "-p", "ironhorse-runtime", "-p", "ironhorse-compile",
            "--bin", "ih_aot_rooted_compile", "--lib",
        ],
        cwd=ENGINE,
        check=True,
        stdout=subprocess.DEVNULL,
    )
    debug = target / "debug"
    helper_source = scratch / "ordinary.rs"
    helper = scratch / "ordinary"
    helper_source.write_text(ORDINARY_COMPILER, encoding="utf-8")
    subprocess.run(
        [
            "rustc", "--edition=2021", str(helper_source),
            "--extern", f"ironhorse_compile={debug / 'libironhorse_compile.rlib'}",
            "-L", f"dependency={debug / 'deps'}", "-o", str(helper),
        ],
        cwd=ENGINE,
        check=True,
    )
    return helper, debug / "ih_aot_rooted_compile"


def producer_outcome(result, output, group, source, code_bytes, symbol_bytes):
    profile, context = (3, 1) if group == "mapped" else (4, 2)
    label = "IH-AOT-ROOTED-1" if group == "mapped" else "IH-AOT-ROOT-DRIVER-1"
    diagnostic = "rooted profile" if group == "mapped" else label
    if result.returncode:
        refusal = re.fullmatch(
            rf"ih_aot_rooted_compile: {re.escape(diagnostic)} "
            r"rejected (compiler output|artifact): ([A-Z][A-Za-z]+)",
            result.stderr.strip(),
        )
        if result.returncode != 1 or not refusal or result.stdout or output.exists():
            raise RuntimeError(f"unexpected producer failure: {result.stderr.strip()}")
        return {"profile": profile, "context": context, "phase": refusal[1], "refusal": refusal[2]}

    binding = json.loads(result.stdout)
    wire = output.read_bytes()
    envelope = struct.unpack_from("<8s4H4I", wire)
    artifact_sha256 = sha256(wire)
    if (
        result.stderr
        or binding["source_utf16le_hex"] != source.hex()
        or binding["entry"] != 0
        or binding["context"] != context
        or binding["verifier_profile"] != label
        or binding["artifact_sha256"] != artifact_sha256
        or envelope[:8] != (b"IHAOT001", 1, profile, 1, 0, 0, code_bytes, symbol_bytes)
        or len(wire) != 64 + code_bytes + symbol_bytes + envelope[8]
    ):
        raise RuntimeError("accepted binding disagrees with the independent compile or input")
    return {"profile": profile, "context": context, "artifact_sha256": artifact_sha256}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target-dir", type=Path, help="reuse a Cargo build directory")
    args = parser.parse_args()
    digest, sources = frozen_inputs()
    observations = []
    with tempfile.TemporaryDirectory(prefix="ih-probe-combined-") as directory:
        scratch = Path(directory)
        target = args.target_dir.resolve() if args.target_dir else scratch / "target"
        helper, producer = build_probes(scratch, target)
        for group, name, source in sources:
            raw = scratch / f"{group}.{name}.utf16le"
            raw.write_bytes(source)
            ordinary = subprocess.check_output([helper, raw], text=True)
            code_bytes, symbol_bytes = map(int, ordinary.split())
            output = raw.with_suffix(".aot")
            mode = "--mapped" if group == "mapped" else "--driver"
            result = subprocess.run([producer, mode, raw, output], capture_output=True, text=True)
            observations.append({
                "group": group,
                "name": name,
                "source_utf16le_sha256": sha256(source),
                "source_units": len(source) // 2,
                "ordinary_code_bytes": code_bytes,
                "ordinary_symbol_bytes": symbol_bytes,
                "producer": producer_outcome(result, output, group, source, code_bytes, symbol_bytes),
            })
    print(json.dumps({"inputs_sha256": digest, "observations": observations}, indent=2))


if __name__ == "__main__":
    main()
