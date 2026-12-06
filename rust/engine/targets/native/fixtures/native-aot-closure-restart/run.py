#!/usr/bin/env python3
"""Exercise the compiler-free rooted restart trial in separate processes."""

import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile


FIXTURE = Path(__file__).resolve().parent
ENGINE = FIXTURE.parents[3]
REPO = FIXTURE.parents[5]
ORDINARY_ATOMS = {
    "seed": (
        "8a780868a06a8ad0871b77b276b8525244651109cd04646b29d9a0031900b576",
        "76b683dc0b7fed2e2aa61d0591946d9fb8ef7d854c144038a7d55c8ad155a040",
    ),
    "invoke": (
        "df8c44d246477f29da6e06435af737a837daa7371edcd44379c7ae5a49925acc",
        "9030e2c3e3b7391b6fa249d67841923fbbc0b33a0f41bd9a6dbe354b874bac5b",
    ),
}
SQLITE = "ironhorse-store-sqlite"
NATIVE_FEATURE = "--features=ironhorse-vm/consensus,ironhorse-vm/native-view-harden"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def build(root, package, target, *options):
    command = [
        "cargo", "build", "--offline", "--locked", "--no-default-features",
        "--message-format=json-render-diagnostics", "-p", package,
        "--bin", target, *options,
    ]
    output = subprocess.check_output(command, cwd=root, text=True)
    messages = [json.loads(line) for line in output.splitlines()]
    assert messages[-1] == {"reason": "build-finished", "success": True}
    artifacts = [record for record in messages if record["reason"] == "compiler-artifact"]
    if package == SQLITE:
        targets = {record["target"]["name"] for record in artifacts}
        assert targets.isdisjoint({"ironhorse_compile", "ironhorse_runtime", "xsnap"})
        vm, = (record for record in artifacts if record["target"]["name"] == "ironhorse_vm")
        features = sorted(vm["features"])
        assert features == ["consensus", "default", "deterministic-math", "native-view-harden"]
        print(f"consumer VM features {features}", flush=True)
    binary, = (
        record["executable"] for record in artifacts
        if record["executable"] and record["target"]["name"] == target
    )
    return binary


def artifact(producer, directory, name):
    source = (FIXTURE / f"ordinary-{name}.js").read_text().encode("utf-16le")
    units = directory / f"{name}.utf16le"
    units.write_bytes(source)
    path = directory / f"{name}.aot"
    binding = json.loads(subprocess.check_output([producer, units, path]))
    wire = path.read_bytes()
    magic, version, profile, goal, flags, reserved, code, symbols, metadata = (
        struct.unpack_from("<8s4H4I", wire)
    )
    assert (magic, version, profile, goal, flags, reserved) == (b"IHAOT001", 1, 3, 1, 0, 0)
    assert len(wire) == 64 + code + symbols + metadata
    code_end = 64 + code
    assert (sha(wire[64:code_end]), sha(wire[code_end:code_end + symbols])) == ORDINARY_ATOMS[name]
    assert binding["artifact_sha256"] == sha(wire)
    assert binding["source_utf16le_hex"] == source.hex()
    assert binding["context"] == 2 and binding["entry"] == 0
    return path, binding["artifact_sha256"], binding["source_utf16le_hex"]


def run(consumer, command, path, boot, seed, invoke, rejected=None):
    result = subprocess.run(
        [consumer, command, path, *boot, seed[0], invoke[0], seed[1], invoke[1],
         seed[2], invoke[2]],
        env={**os.environ, "RUST_MIN_STACK": "33554432"},
        text=True, capture_output=True,
    )
    print(f"{command} {path.name}", flush=True)
    print(result.stdout, end="", flush=True)
    if result.stderr:
        print(result.stderr, end="", flush=True)
    if rejected:
        assert result.returncode != 0 and rejected in result.stderr
        assert "validated frontier" not in result.stdout
        assert "invoke raw=" not in result.stdout
        assert "published frontier" not in result.stdout
    else:
        assert result.returncode == 0, f"{command} exited with status {result.returncode}"
        assert "math_provider=libm-0.2.16-soft" in result.stdout
    return result.stdout


def check_consumer_dependencies():
    tree = subprocess.check_output(
        ["cargo", "tree", "--offline", "--locked", "--no-default-features",
         "-e", "normal,build", "-p", SQLITE, NATIVE_FEATURE],
        cwd=REPO, text=True,
    )
    for forbidden in ("ironhorse-compile", "ironhorse-runtime", "xsnap"):
        assert forbidden not in tree, f"unexpected consumer dependency: {forbidden}"
    print("consumer dependencies verified", flush=True)


def main():
    check_consumer_dependencies()
    producer = build(ENGINE, "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = build(REPO, SQLITE, "ih_aot_rooted_restart", NATIVE_FEATURE)
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        boot = directory / "boot.code", directory / "boot.symbols"
        for atom, path in zip(("code", "symbols"), boot):
            subprocess.run([producer, "--boot", atom, path], check=True)
        seed = artifact(producer, directory, "seed")
        invoke = artifact(producer, directory, "invoke")
        uninterrupted = run(
            consumer, "uninterrupted", directory / "uninterrupted.sqlite", boot, seed, invoke,
        )
        disk = directory / "restart.sqlite"
        run(consumer, "publish", disk, boot, seed, invoke)
        run(
            consumer, "resume", disk, boot, (directory / "absent.aot", *seed[1:]), invoke,
            rejected="open ",
        )
        run(
            consumer, "resume", disk, boot, (invoke[0], *seed[1:]), invoke,
            rejected="artifact differs from trusted catalog",
        )
        run(
            consumer, "resume", disk, boot, (seed[0], seed[1], invoke[2]), invoke,
            rejected="catalog rejected",
        )
        run(
            consumer, "resume", disk, boot, invoke, seed,
            rejected="incompatible native publication profile",
        )
        reopened = run(consumer, "resume", disk, boot, seed, invoke)
        uninterrupted_receipt, = (
            line for line in uninterrupted.splitlines() if line.startswith("invoke raw=")
        )
        reopened_receipt, = (
            line for line in reopened.splitlines() if line.startswith("invoke raw=")
        )
        assert uninterrupted_receipt == reopened_receipt
        assert "short delivery refused: Err(Fuel" in reopened
        assert "published frontier=2" in uninterrupted and "published frontier=2" in reopened
        prior = sha(disk.read_bytes())
        inspected = run(consumer, "inspect", disk, boot, seed, invoke)
        assert "inspected frontier=2" in inspected and "invoke raw=" not in inspected
        assert sha(disk.read_bytes()) == prior


if __name__ == "__main__":
    main()
